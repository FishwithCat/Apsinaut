//! A short, deterministic water response for the equatorial ocean entry.
//! Shapes are illustrative. No mesh displacement feeds back into the orbit.
use super::{Angle, DisplayPoint, Layer, MeteorView, RADIUS_M, RenderOrigin, SimulationClock};
use crate::{simulation::entry::SPLASH_S, terrain::smooth};
use bevy::{
    math::DVec3,
    mesh::{Indices, PrimitiveTopology},
    prelude::*,
};
use std::f64::consts::TAU;

#[derive(Component)]
pub(super) struct Water;

pub(super) fn draw(
    clock: Res<SimulationClock>,
    time: Res<Time<Fixed>>,
    view: Res<MeteorView>,
    origin: RenderOrigin,
    water: Single<(&Mesh3d, &mut Visibility), With<Water>>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut previous: Local<Option<(f64, DVec3)>>,
) {
    let entry = clock.entry().unwrap();
    let seconds = entry.time(time.overstep_fraction_f64());
    let (mesh, mut visible) = water.into_inner();
    let ruler = matches!(view.angle, Angle::Scale);
    if view.layer == Layer::Combined
        && let Some((hit, age)) = entry.splash(seconds)
        && (age > 0. || ruler)
    {
        let eye = origin.position_m();
        if previous.replace((seconds, eye)) != Some((seconds, eye)) {
            *meshes.get_mut(mesh).unwrap() = geometry(hit, age, eye, ruler);
        }
        *visible = Visibility::Inherited;
    } else {
        *visible = Visibility::Hidden;
    }
}

// Four flat swatches under the meteor camera's fixed Reinhard curve.
const DEEP: Vec3 = Vec3::new(0.025, 0.21, 0.32);
const BLUE: Vec3 = Vec3::new(0.065, 0.58, 0.79);
const SURF: Vec3 = Vec3::new(0.48, 1.45, 1.66);
const FOAM: Vec3 = Vec3::new(3.7, 5.1, 5.2);

// Local meters, +X downrange, +Y up, +Z across the track. Subtract the
// eye in Earth-fixed f64 before converting to the renderer's Earth radii.
struct Facets {
    origin: DVec3,
    basis: bevy::math::DMat3,
    positions: Vec<[f32; 3]>,
    colors: Vec<[f32; 4]>,
    indices: Vec<u32>,
}

impl Facets {
    fn triangle(&mut self, a: DVec3, b: DVec3, c: DVec3, color: Vec3) {
        let normal = (b - a).cross(c - a).normalize_or_zero();
        let key = DVec3::new(-0.52, 0.71, 0.48);
        let shade = 0.44 + 0.77 * normal.dot(key).abs() as f32;
        let i = self.positions.len() as u32;
        for p in [a, b, c] {
            let relative = self.origin + self.basis * p;
            self.positions
                .push((relative / RADIUS_M).as_vec3().to_array());
        }
        self.colors
            .extend([(color * shade).extend(1.).to_array(); 3]);
        // Both faces of a thin sheet are visible from above.
        self.indices.extend([i, i + 1, i + 2, i, i + 2, i + 1]);
    }

    // Join adjacent radial profiles. A shared seam and split vertices give
    // the folded sheet continuous edges and a single color on each triangle.
    fn sheet<const N: usize>(
        &mut self,
        sides: usize,
        profile: impl Fn(usize, DVec3) -> [(DVec3, Vec3); N],
    ) {
        let column = |i| profile(i, radial(TAU * i as f64 / sides as f64));
        let mut a = column(0);
        for i in 1..=sides {
            let b = column(i % sides);
            for j in 1..N {
                let (p, tint) = a[j - 1];
                let (q, next) = b[j - 1];
                // Key the tint to this panel so a falling drop or a
                // disappearing sheet never changes the remaining colors.
                let panel = (i * N + j) * 2;
                let tint = tint * (0.72 + 0.56 * noise(panel) as f32);
                let next = next * (0.72 + 0.56 * noise(panel + 1) as f32);
                let (r, s) = (a[j].0, b[j].0);
                if noise(113 * j + i) > 0.5 {
                    self.triangle(p, q, r, tint);
                    self.triangle(q, s, r, next);
                } else {
                    self.triangle(p, q, s, next);
                    self.triangle(p, s, r, tint);
                }
            }
            a = b;
        }
    }

    fn ruler(&mut self, up: DVec3) {
        // Five adjacent one-meter bars 5 mm above sea level. Use true
        // east and south regardless of the direction of the strike.
        let east = DVec3::Y.cross(up).normalize();
        self.basis = bevy::math::DMat3::from_cols(east, up, east.cross(up));
        for i in 0..5 {
            let a = DVec3::new(-11.8 + f64::from(i), 0.005, 6.8);
            let b = a + DVec3::X;
            let depth = DVec3::Z * 0.2;
            let color = Vec3::splat(if i % 2 == 0 { 12. } else { 0.004 });
            self.triangle(a, b, b + depth, color);
            self.triangle(a, b + depth, a + depth, color);
        }
    }

    fn drop(&mut self, center: DVec3, velocity: DVec3, size: f64, tint: Vec3) {
        let axis = velocity.normalize();
        let (u, v) = axis.any_orthonormal_pair();
        let length = size * (1.02 + 0.083 * velocity.length());
        let belt = [u, v, -u, -v].map(|p| center + size * p);
        for i in 0..4 {
            let (a, b) = (belt[i], belt[(i + 1) % 4]);
            self.triangle(a, b, center + axis * length, tint);
            self.triangle(b, a, center - axis * length * 1.25, tint * 0.54);
        }
    }
}

fn radial(angle: f64) -> DVec3 {
    DVec3::new(angle.cos(), 0., angle.sin())
}

// Stable per-lobe and per-droplet variation, independent of render rate.
fn noise(i: usize) -> f64 {
    let x = (i as u32 + 1).wrapping_mul(0x9e37_79b9);
    f64::from((x ^ (x >> 16)).wrapping_mul(0x85eb_ca6b)) / f64::from(u32::MAX)
}

// Reference crown foot in meters before the impact energy scaling.
// Use its nominal radius as the characteristic wavelength of the two
// stylized crests. See doc/PLAN.md for the limits of this approximation.
const FOOT_M: f64 = 0.13;
const EXPANSION_M: f64 = 1.435;
const GRAVITY_M_S2: f64 = 9.81;

struct Ripples {
    wavelength_m: f64,
    speed_m_s: f64,
    period_s: f64,
}

impl Ripples {
    fn new(scale: f64) -> Self {
        let wavelength_m = (FOOT_M + EXPANSION_M) * scale;
        // Deep-water phase speed tracks a crest, not the energy envelope.
        let speed_m_s = (GRAVITY_M_S2 * wavelength_m / TAU).sqrt();
        Self {
            wavelength_m,
            speed_m_s,
            period_s: wavelength_m / speed_m_s,
        }
    }

    // Both crests start at the expanding source boundary. The brief
    // expansion adds to phase motion only during water entry.
    fn radius_m(&self, rock_radius_m: f64, spread: f64, travel_s: f64) -> f64 {
        rock_radius_m + (self.wavelength_m - rock_radius_m) * spread + self.speed_m_s * travel_s
    }

    fn draw(&self, water: &mut Facets, rock_radius_m: f64, spread: f64, age_s: f64) {
        let y = DVec3::Y;
        for (j, delay_s) in [0., self.period_s].into_iter().enumerate() {
            let travel_s = age_s - delay_s;
            if travel_s <= 0. {
                continue;
            }
            let radius = self.radius_m(rock_radius_m, spread, travel_s);
            let cycles = travel_s / self.period_s;
            let fade = (1. - smooth(2.1, SPLASH_S, age_s)) / (1. + 0.72 * cycles);
            let width = (radius * 0.44).min(self.wavelength_m * 0.24) * fade.sqrt();
            water.sheet(12, |i, dir| {
                let chop = noise(i + 93 * j);
                let base = dir * radius;
                let lip_half_width = width * (0.005 + 0.365 * chop);
                let h =
                    self.wavelength_m * (0.032 + 0.038 * chop) * fade * smooth(0., 0.18, cycles);
                let crest = base + y * (h - 0.006 - (1. - chop) * smooth(1.3, 3.8, age_s) * 0.042);
                let lip = if chop > 0.46 { FOAM } else { BLUE };
                let white = (1. - smooth(1.2, 3.35, age_s)) * if j == 0 { 1. } else { 0.52 };
                let tint = BLUE.lerp(lip, white as f32);
                [
                    (base - dir * width - y * 0.025, DEEP),
                    (crest - dir * lip_half_width, tint),
                    (
                        crest + dir * lip_half_width,
                        if chop < 0.4 { DEEP } else { BLUE },
                    ),
                    (base + dir * width - y * 0.025, DEEP),
                ]
            });
        }
    }
}

fn geometry(hit: DisplayPoint, age_s: f64, eye: DVec3, ruler: bool) -> Mesh {
    let up = hit.position_m.normalize();
    let v = hit.air_relative_velocity_m_s;
    let downrange = v
        .reject_from_normalized(up)
        .try_normalize()
        .unwrap_or_else(|| up.any_orthonormal_vector());
    let basis = bevy::math::DMat3::from_cols(downrange, up, downrange.cross(up));
    let mut water = Facets {
        origin: up * RADIUS_M - eye,
        basis,
        positions: Vec::new(),
        colors: Vec::new(),
        indices: Vec::new(),
    };
    // Scale a reference splash by normal kinetic energy. Gravitational
    // work to lift a similar water volume scales with length to the fourth.
    let energy_j = 0.5 * hit.mass_kg * v.dot(up).powi(2);
    let scale = (energy_j / 1.75e6).sqrt().sqrt();
    let t = age_s / scale.sqrt();
    let drift = v.dot(downrange) / -v.dot(up);
    water.basis *= scale;
    let spread = 1. - (-5. * t).exp();
    let center = DVec3::X * (drift * 2.5 * spread);
    let y = DVec3::Y;

    // Five uneven folds. The low cuts between them let the sky and the
    // far lip show through. Each pair of shoulders shares one foam cap.
    const RIM: [f64; 20] = [
        3.0, 2.1, 0.48, 0.59, 1.47, 1.04, 0.32, 0.84, 2.21, 2.75, 0.93, 0.47, 1.53, 2.14, 0.94,
        0.63, 3.52, 2.31, 0.62, 1.19,
    ];
    let rise = (1. - (-9. * t).exp()) * (1. - smooth(0.24, 1.02, t));
    if rise > 0. {
        water.sheet(RIM.len(), |i, dir| {
            let h = rise * RIM[i] * (1. + 0.36 * drift * dir.x);
            let base = center + dir * (FOOT_M + (EXPANSION_M + 0.37 * (noise(i) - 0.5)) * spread);
            let curl = 0.16 + 0.24 * noise(i + 8) + 0.77 * t;
            let across = dir.cross(y);
            let rim = base + (dir * curl + y + across * (0.22 * noise(i + 1) - 0.11)) * h;
            let lip = 0.16 + 0.24 * noise(i + 43);
            [
                (base + dir * spread * 0.76 - y * 0.04, BLUE),
                (base + y * h * 0.38, if i % 3 == 0 { SURF } else { BLUE }),
                (rim - (y + dir * 1.16) * h * lip, FOAM),
                (rim - y * h * 0.08, FOAM),
                (rim - dir * h * 0.11, SURF),
                (rim - (dir + y * 0.37) * h * 0.32, BLUE),
                (base + (y * 0.4 - dir * 0.14) * h, DEEP),
                (base - dir * spread * 0.74 - y * 0.02, DEEP),
            ]
        });
    }

    // A leaning return jet. The lip splits as the column narrows and falls.
    let jet = smooth(0.22, 0.74, t) * (1. - smooth(0.74, 1.54, t));
    if jet > 0. {
        let axis = y + DVec3::X * drift * t;
        let heights = [3.44, 3.21, 2.39, 2.96, 2.78, 2.11, 2.75, 3.15];
        // Submerge the foot as the jet collapses instead of removing a
        // full-width patch of foam in a single frame.
        let foot = center - y * 0.11 * (1. - smooth(0., 0.22, jet));
        water.sheet(heights.len(), |i, dir| {
            let shoulder = 0.41 + 0.28 * noise(i);
            let top = foot + axis * (heights[i] * jet) + dir * shoulder;
            let waist = foot + dir * (0.49 + 0.23 * noise(i + 2)) + y * 1.37 * jet;
            [
                (foot + dir * (1.43 + 0.53 * noise(i + 7)) - y * 0.04, DEEP),
                (
                    foot + dir * 1.04 + y * jet * (0.42 + 0.54 * noise(i + 31)),
                    BLUE,
                ),
                (waist, if i % 3 == 2 { BLUE } else { SURF }),
                (
                    waist.lerp(top, 0.54 + 0.30 * noise(i + 67)) - dir * 0.17,
                    FOAM,
                ),
                (top, FOAM),
                (top - (dir + y * jet) * 0.39, SURF),
                (foot + axis * 1.83 * jet, SURF),
            ]
        });
    }

    // Two bursts of ballistic spray. Keep the smaller second burst close
    // to the rising jet so the cap appears to separate as it slows.
    for i in 0..24 {
        let rebound = i >= 16;
        let launch = if rebound { 0.52 } else { 0. } + 0.09 * noise(i + 57);
        let dt = t - launch;
        if dt <= 0. {
            continue;
        }
        let dir = radial(TAU * (i as f64 + 0.6 * noise(i)) / if rebound { 8. } else { 16. });
        let (origin, speed, lift) = if rebound {
            (
                DVec3::X * drift * 3. + y * 2.14,
                2.6,
                5.4 + 2.6 * noise(i + 217),
            )
        } else {
            (dir * 0.74, 6.1, 6.1 + 4.1 * noise(i + 217))
        };
        let initial = dir * speed * (0.6 + 0.65 * noise(i + 41)) + y * lift + DVec3::X * drift * 3.;
        let position = origin + initial * dt - y * (0.5 * GRAVITY_M_S2 * dt * dt);
        if position.y <= 0. {
            continue;
        }
        let size = (0.065 + 0.133 * noise(i + 96).powi(2))
            * smooth(0., 0.11, dt)
            * smooth(0., 0.34, position.y);
        let tint = if i % 3 == 0 { SURF } else { FOAM };
        water.drop(position, initial - y * GRAVITY_M_S2 * dt, size, tint);
    }

    // The waves and the capture ruler use actual meters. Undo the
    // reference mesh scaling before placing them in the tangent plane.
    water.basis = basis;
    Ripples::new(scale).draw(&mut water, hit.radius_m, spread, age_s);
    if ruler {
        water.ruler(up);
    }
    Mesh::new(PrimitiveTopology::TriangleList, default())
        .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, water.positions)
        .with_inserted_attribute(Mesh::ATTRIBUTE_COLOR, water.colors)
        .with_inserted_indices(Indices::U32(water.indices))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::simulation::entry::Timeline;
    use apsinaut_physics::meteor_entry::ThermalModel;
    use bevy::mesh::VertexAttributeValues;

    #[test]
    fn wave_spacing_and_speed_share_one_length_scale() {
        for scale in [0.5, 1., 1.08, 2.] {
            let waves = Ripples::new(scale);
            let leading = waves.radius_m(0.24, 1., 2.5);
            let trailing = waves.radius_m(0.24, 1., 2.5 - waves.period_s);
            // 1e-12 covers f64 subtraction of meter-scale radii and
            // rounding of the square root in the phase speed (m/s).
            assert!((leading - trailing - waves.wavelength_m).abs() < 1e-12);
            assert!((waves.speed_m_s - GRAVITY_M_S2 * waves.period_s / TAU).abs() < 1e-12);
        }
    }

    #[test]
    fn splash_keeps_broad_flat_faces_through_rebound() {
        let timeline = Timeline::new(false, ThermalModel::Ablation);
        let hit = timeline.impact().unwrap();
        let eye = hit.position_m - 14. * DVec3::Y;
        // Count distinct geometric triangles before double-sided indexing.
        // At peak overlap: 280 crown, 96 jet, 24 octahedra, two 72-face waves.
        for age in [0.065, 0.35, 0.74, 1.42, 2.5] {
            let mesh = geometry(hit, age, eye, false);
            let faces = mesh.count_vertices() / 3;
            assert!((1..=712).contains(&faces));
            if age == 2.5 {
                assert_eq!(faces, 144); // Only the two angular wave fronts remain.
            }
            let VertexAttributeValues::Float32x4(colors) =
                mesh.attribute(Mesh::ATTRIBUTE_COLOR).unwrap()
            else {
                panic!("expected flat splash colors");
            };
            // Every face repeats one exact RGB value at all three corners.
            for [a, b, c] in colors.as_chunks::<3>().0 {
                assert_eq!(a, b);
                assert_eq!(b, c);
            }
        }
    }
}
