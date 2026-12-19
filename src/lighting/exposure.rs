//! Meter the visible disks in the current camera, including disks smaller
//! than a pixel grid cell. All scene coordinates here are body-fixed meters.
use crate::{
    body::{BODIES, SurfaceState},
    capture::Capture,
    celestial::SkyState,
    terrain::smooth,
    view::Orbit,
};
use bevy::{
    math::{DVec2, DVec3},
    prelude::*,
    render::view::{ColorGrading, Tonemapping},
};

// Unit radiance is a normal, white Lambertian reflector at one AU.
// Integrating the uniform photosphere over its projected solid angle
// gives pi * radiance * (radius / distance)^2 incident irradiance.
const AU_M: f64 = 149_597_870_700.;
pub(super) const NIGHT_GAIN: f64 = 64.;

pub(super) fn solar_radiance(sky: &SkyState) -> f64 {
    (AU_M / BODIES[sky.source].radius_m).powi(2)
}

// Bounds on a unit focal plane, clipped to the camera. A disk
// that surrounds the eye in this projection can span the entire axis.
fn span(offset: f64, depth: f64, radius: f64, limit: f64) -> (f64, f64) {
    let distance = offset.hypot(depth);
    if distance <= radius {
        return (-limit, limit);
    }
    let angle = offset.atan2(depth);
    let half = (radius / distance).asin();
    let project = |a: f64| a.clamp(-limit.atan(), limit.atan()).tan();
    (project(angle - half), project(angle + half))
}

fn hit(center: DVec3, radius: f64, ray: DVec3) -> Option<f64> {
    let along = center.dot(ray);
    let disc = radius * radius - center.cross(ray).length_squared();
    (along > 0. && disc >= 0.).then(|| (along - disc.sqrt()).max(0.))
}

// Approximate the penumbra for metering only. The shaders evaluate the
// overlapping disk area per fragment. A smooth edge avoids exposure steps.
fn transmission(sky: &SkyState, point: DVec3, receiver: usize) -> f64 {
    let sun = sky.light_m() - point;
    let direction = sun.normalize();
    let mut light = 1.;
    for (i, body) in BODIES.iter().enumerate() {
        if i == receiver || i == sky.source {
            continue;
        }
        let delta = sky.poses[i].center_m - point;
        let along = delta.dot(direction);
        if along > 0. && along < sun.length() {
            let penumbra = BODIES[sky.source].radius_m * along / sun.length();
            let separation = delta.cross(direction).length();
            let covered = (body.radius_m / penumbra).min(1.).powi(2);
            let inner = (body.radius_m - penumbra).abs();
            let outer = body.radius_m + penumbra;
            light *= 1. - covered * (1. - smooth(inner, outer, separation));
        }
    }
    light
}

fn meter(sky: &SkyState, eye: DVec3, rotation: Quat, half: DVec2) -> f32 {
    let camera = rotation.as_dquat().normalize();
    // Keep the eye just outside the local sphere on below-datum terrain.
    let sphere = |i: usize| {
        let center = sky.poses[i].center_m - eye;
        (center, BODIES[i].radius_m.min(center.length() - 0.01))
    };
    let mut reflected = 0.;
    let mut solar_area = 0.;
    // Stratify each projected disk separately so the Moon still contributes
    // beside a planet hundreds of pixels across. Weight by viewport area.
    const N: usize = 16;
    for (i, body) in BODIES.iter().enumerate() {
        let (center, radius) = sphere(i);
        let local = camera.inverse() * center;
        if local.z >= radius {
            continue;
        }
        let (left, right) = span(local.x, -local.z, radius, half.x);
        let (bottom, top) = span(local.y, -local.z, radius, half.y);
        let step = DVec2::new(right - left, top - bottom) / N as f64;
        let area = step.x * step.y / (4. * half.x * half.y);
        if area <= 0. {
            continue;
        }
        for y in 0..N {
            for x in 0..N {
                let xy = DVec2::new(left, bottom) + (DVec2::new(x as f64, y as f64) + 0.5) * step;
                let ray = camera * xy.extend(-1.).normalize();
                let Some(t) = hit(center, radius, ray) else {
                    continue;
                };
                if (0..BODIES.len()).any(|j| {
                    let (c, r) = sphere(j);
                    j != i && hit(c, r, ray).is_some_and(|d| d < t)
                }) {
                    continue;
                }
                if body.is_star() {
                    solar_area += area;
                } else {
                    let p = eye + t * ray;
                    let sun = sky.light_m() - p;
                    let normal = (t * ray - center) / radius;
                    let incidence = normal.dot(sun.normalize()).max(0.);
                    if incidence > 0. {
                        // Mean diffuse reflectance proxy for the display-color meshes.
                        reflected += area
                            * 0.22
                            * incidence
                            * transmission(sky, p, i)
                            * (AU_M / sun.length()).powi(2);
                    }
                }
            }
        }
    }
    // At touchdown a sloping skyline can fill the view above the
    // spherical horizon. Include nearby sunlit ground in the adaptation
    // field and, on Earth, the bright sky above it. Both fade with altitude.
    let active = &BODIES[sky.active];
    if !active.is_star() {
        let height = eye.length() - active.radius_m;
        let light = sky.light_m() - eye;
        let elevation = eye.normalize().dot(light.normalize());
        let local = if active.atmosphere {
            0.08 * (1. - smooth(0., 100_000., height)) * smooth(-0.24, 0.2, elevation)
        } else {
            0.12 * (1. - smooth(10_000., 100_000., height)) * elevation.max(0.)
        };
        reflected += local * transmission(sky, eye, sky.active) * (AU_M / light.length()).powi(2);
    }
    let sun = solar_radiance(sky);
    let mean = reflected + sun * solar_area;
    // Compress the range of adaptation. Allow up to six stops in deep
    // shadow and meter for photospheric detail when the Sun fills the lens.
    let gain = 1.9 + (NIGHT_GAIN - 1.9) / (1. + mean / 2.0e-7).sqrt();
    let solar = smooth(0.002, 0.035, solar_area);
    ((1. - solar) * gain.log2() + solar * (2.95 / sun).log2()) as f32
}

fn adapt(previous: f32, target: f32, seconds: f32) -> f32 {
    // Bright adaptation is faster. Use real seconds even when time is paused.
    let tau = if target < previous { 0.22 } else { 1.6 };
    target + (previous - target) * (-seconds / tau).exp()
}

pub(super) fn expose(
    sky: Res<SkyState>,
    time: Res<Time<Real>>,
    orbit: Res<Orbit>,
    surface: Res<SurfaceState>,
    capture: Option<Res<Capture>>,
    mut camera: Single<
        (&Transform, &Projection, &mut Tonemapping, &mut ColorGrading),
        With<Camera3d>,
    >,
    mut previous: Local<Option<(usize, f32)>>,
) {
    let (transform, projection, tone, grading) = &mut *camera;
    if sky.studio {
        tone.set_if_neq(Tonemapping::None);
        *previous = None;
        return;
    }
    tone.set_if_neq(Tonemapping::Reinhard);
    let Projection::Perspective(lens) = &**projection else {
        return;
    };
    let half = DVec2::new(f64::from(lens.aspect_ratio), 1.) * (0.5 * f64::from(lens.fov)).tan();
    let eye = orbit.observer_m(&BODIES[sky.active], &surface);
    let target = meter(&sky, eye, transform.rotation, half);
    // Reset at camera cuts between bodies. Captures must be independent
    // of GPU settling and readback time.
    let ev = match (*previous, capture) {
        (Some((body, old)), None) if body == sky.active => adapt(old, target, time.delta_secs()),
        _ => target,
    };
    grading.global.exposure = ev;
    *previous = Some((sky.active, ev));
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{celestial::CelestialPlugin, earth, moon, simulation::SimulationClock};

    fn scene(body: crate::body::Body, utc: &str) -> SkyState {
        let mut app = App::new();
        app.insert_resource(body)
            .insert_resource(SimulationClock::at(utc, true).unwrap())
            .add_plugins(CelestialPlugin {
                studio: false,
                interactive: false,
            });
        app.world_mut().remove_resource().unwrap()
    }

    fn view(sky: &SkyState, eye: DVec3, direction: DVec3) -> f32 {
        let rotation = Transform::IDENTITY
            .looking_to(direction.normalize().as_vec3(), Vec3::Y)
            .rotation;
        meter(
            sky,
            eye,
            rotation,
            DVec2::new(1.6, 1.) * 21_f64.to_radians().tan(),
        )
    }

    #[test]
    fn small_moon_dims_the_sky_until_totality() {
        let look_at_moon = |utc| {
            let sky = scene(earth::BODY, utc);
            let (slot, _) = earth::BODY
                .targets()
                .find(|(_, b)| b.id == moon::BODY.id)
                .unwrap();
            let direction = sky.poses[slot].center_m.normalize();
            view(
                &sky,
                direction * (earth::BODY.radius_m + 400_000.),
                direction,
            )
        };
        let full = look_at_moon("2026-03-03T08:00:00Z");
        let partial = look_at_moon("2026-03-03T10:30:00Z");
        let total = look_at_moon("2026-03-03T11:34:00Z");
        // The ~10 px disk falls between wide grid samples. Require a
        // two-stop recovery (4x gain), leaving headroom for phase sampling.
        assert!(
            full < partial && partial < total && total > full + 2.,
            "EV full {full}, partial {partial}, total {total}"
        );
    }

    #[test]
    fn foreground_and_frame_edges_exclude_the_sun() {
        let sky = scene(earth::BODY, "2026-03-23T01:00:00Z");
        let sun = sky.light_m().normalize();
        let eye = -sun * (earth::BODY.radius_m + 400_000.);
        let hidden = view(&sky, eye, sun);
        let outside = view(&sky, eye, sun.any_orthonormal_vector());
        let visible = view(&sky, -eye, sun);
        let daylight = view(&sky, -eye, -sun);
        // Fully hidden Sun and dark terrain should recover at least
        // four stops over direct sunlight or a frame full of lit ground.
        assert!(outside.min(hidden) > daylight.max(visible) + 4.);
    }

    #[test]
    fn sunlit_lunar_slopes_still_meter_above_the_horizon() {
        let gain = |utc| {
            let sky = scene(moon::BODY, utc);
            let eye =
                moon::BODY.position_m(-20.08_f64.to_radians(), 9.62_f64.to_radians(), -3_400.);
            let up = eye.normalize();
            // Look 30 degrees above the local eastern horizon, away
            // from Earth and the Sun. A reference sphere misses the slope.
            let east = DVec3::Y.cross(up).normalize();
            view(&sky, eye, east + up / 3_f64.sqrt())
        };
        // At most two stops in sunlight keeps highlights below clipping.
        // Totality should recover at least three more stops of starlight.
        let lit = gain("2026-03-06T12:00:00Z");
        let shadow = gain("2026-03-03T11:34:00Z");
        assert!(lit < 2. && shadow > lit + 3.);
    }

    #[test]
    fn adaptation_is_asymmetric_and_frame_rate_independent() {
        let fast = adapt(6., 1., 0.5);
        let slow = adapt(1., 6., 0.5);
        assert!(fast > 1. && slow < 6. && 6. - fast > slow - 1.);
        for (a, b) in [(1., 6.), (6., 1.)] {
            let stepped = (0..60).fold(a, |ev, _| adapt(ev, b, 1. / 60.));
            // Allow accumulated f32 rounding over 60 exponential steps.
            assert!((stepped - adapt(a, b, 1.)).abs() < 1e-5);
        }
    }
}
