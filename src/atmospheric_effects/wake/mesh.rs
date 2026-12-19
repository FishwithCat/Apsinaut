//! Three nested faceted shells close to the camera. Crossfade to sampled
//! disks as the core approaches a pixel. All geometry uses body-fixed meters
//! until the final subtraction of the camera origin.
use super::{
    AtmosphericSample, Kind, Parcel,
    profile::{Profile, tip},
};
use crate::body::Body;
use bevy::{
    math::DVec3,
    mesh::{Indices, PrimitiveTopology},
    prelude::*,
};

const SIDES: usize = 7;
const INTERVAL_S: f64 = 0.0001;
const EXPANSION_M_S: f64 = 190.;
type Ring = [DVec3; SIDES];

struct Geometry {
    body: Body,
    eye_m: DVec3,
    positions: Vec<[f32; 3]>,
    colors: Vec<[f32; 4]>,
    uv: Vec<[f32; 2]>,
    indices: Vec<u32>,
}

impl Geometry {
    fn triangle(&mut self, a: DVec3, b: DVec3, c: DVec3, rgb: DVec3) {
        let i = self.positions.len() as u32;
        for point in [a, b, c] {
            self.positions
                .push(self.body.render_position(point - self.eye_m).to_array());
        }
        self.colors.extend([rgb.as_vec3().extend(0.).to_array(); 3]);
        self.uv.extend([[0., 0.]; 3]);
        // Each facet emits from either side under the default backface culling.
        self.indices.extend([i, i + 1, i + 2, i, i + 2, i + 1]);
    }

    fn band(&mut self, old: Ring, ring: Ring, seed: usize, color: impl Fn(usize) -> DVec3) {
        for j in 0..SIDES {
            let k = (j + 1) % SIDES;
            let rgb = color(j);
            self.triangle(
                old[j],
                old[k],
                ring[k],
                rgb * (0.19 + noise(seed + j) * 0.72),
            );
            self.triangle(
                old[j],
                ring[k],
                ring[j],
                rgb * (0.13 + noise(seed + j + 11) * 0.90),
            );
        }
    }

    fn disk(&mut self, p: &Parcel, age_s: f64, gain: f64, taper: f64) {
        const UNIT_W_M2: f64 = 8e6;
        let center = self.body.render_position(p.center_m(age_s) - self.eye_m);
        let (radius_m, tint) = match p.kind {
            Kind::Gas => (
                p.radius_m + EXPANSION_M_S * age_s,
                p.tint * DVec3::new(1., 0.54, 0.21),
            ),
            Kind::Grain => (p.radius_m, p.tint),
        };
        // Integral of (1 - r²)³ on the unit disk is pi/4.
        let area_m2 = std::f64::consts::FRAC_PI_4 * radius_m.powi(2);
        let rgb = (tint * (gain * p.power_w(age_s) / (area_m2 * UNIT_W_M2))).as_vec3();
        let i = self.positions.len() as u32;
        self.positions.extend([center.to_array(); 4]);
        self.colors.extend(
            [rgb.extend((taper * radius_m / self.body.radius_m) as f32)
                .to_array(); 4],
        );
        self.uv.extend([[-1., -1.], [1., -1.], [1., 1.], [-1., 1.]]);
        self.indices.extend([i, i + 1, i + 2, i, i + 2, i + 3]);
    }

    // A triangular ember with a long trailing point aligned to its own velocity.
    fn grain(&mut self, p: &Parcel, age_s: f64, gain: f64) {
        // Roll off the brightest sparks before their near and far faces add.
        let watts = p.power_w(age_s);
        let power = 3. * watts / (13_500. + watts);
        let center = p.center_m(age_s);
        let Some(axis) = p.velocity_m_s.try_normalize() else {
            return;
        };
        let (right, up) = axis.any_orthonormal_pair();
        let size = 0.55 * p.radius_m * power.min(1.).sqrt();
        let tip = center + axis * size * 1.3;
        let tail = center - axis * size * (5. + 6. * power.min(1.));
        let rgb = DVec3::new(9.7, 2.8, 0.43) * (gain * power);
        let base = [right, -0.5 * right + 0.866 * up, -0.5 * right - 0.866 * up]
            .map(|v| center + size * v);
        for j in 0..3 {
            let (a, b) = (base[j], base[(j + 1) % 3]);
            self.triangle(tip, a, b, rgb);
            self.triangle(tail, b, a, rgb * 0.56);
        }
    }

    fn finish(self) -> Mesh {
        Mesh::new(PrimitiveTopology::TriangleList, default())
            .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, self.positions)
            .with_inserted_attribute(Mesh::ATTRIBUTE_UV_0, self.uv)
            .with_inserted_attribute(Mesh::ATTRIBUTE_COLOR, self.colors)
            .with_inserted_indices(Indices::U32(self.indices))
    }
}

// Fixed age bins anchor the pattern to the flow. Vary it continuously in
// simulation time so rewinds and different display rates see the same folds.
struct Section {
    bin: usize,
    center_m: DVec3,
    radius_m: f64,
    signal: f64,
}

fn sections(gas: &[&Parcel], now_s: f64) -> Vec<Section> {
    let bin = |p: &Parcel| ((now_s - p.birth_s) / INTERVAL_S) as usize;
    gas.chunk_by(|a, b| bin(a) == bin(b))
        .map(|slice| {
            let mut center = DVec3::ZERO;
            let mut radius = 0.;
            let mut power = 0.;
            let mut duration = 0.;
            for p in slice {
                let age = now_s - p.birth_s;
                center += p.center_m(age) * p.duration_s;
                radius += (p.radius_m + EXPANSION_M_S * age) * p.duration_s;
                power += p.power_w(age);
                duration += p.duration_s;
            }
            let radius_m = radius / duration;
            // Normalize to 100 µs of release and the expanding cross section.
            // 50 MW per square meter sets the artistic linear brightness scale.
            let signal = power * (INTERVAL_S / duration) / (50e6 * radius_m.powi(2));
            Section {
                bin: bin(slice[0]),
                center_m: center / duration,
                radius_m,
                signal,
            }
        })
        .collect()
}

fn noise(i: usize) -> f64 {
    let hash = (i as u32).wrapping_mul(0x9e37_79b9);
    f64::from(hash ^ hash.rotate_left(13)) / f64::from(u32::MAX)
}

// At peak speed one age interval spans several rock radii. Resolve the
// turn around the shoulders in body units before joining the sampled wake.
// Rows run downstream, columns are the gold, amber and copper radii.
const PROFILE: [[f64; 3]; 4] = [
    [0.36, 1.12, 1.38], // near the shock flanks
    [0.46, 1.08, 1.48], // shoulders
    [0.49, 0.93, 1.34], // trailing pole
    [0.31, 0.61, 0.90], // neck
];

fn root(
    geometry: &mut Geometry,
    head: AtmosphericSample,
    axis: DVec3,
    layer: usize,
    rgb: DVec3,
    neck_m: f64,
) -> Ring {
    let (right, up) = axis.any_orthonormal_pair();
    let eye = (geometry.eye_m - head.position_m).normalize_or_zero();
    let neck = 1. + neck_m / head.radius_m;
    let distances = [-0.36, 0.35, 1., neck];
    let ring_at = |row: usize| {
        let seed = layer * 637 + row * 53;
        let center = head.position_m - axis * (distances[row] * head.radius_m);
        let ring: Ring = std::array::from_fn(|j| {
            let angle = std::f64::consts::TAU
                * (j as f64 + 0.173 * layer as f64 + 0.23 * (row % 2) as f64)
                / SIDES as f64;
            let (sin, cos) = angle.sin_cos();
            let radius = PROFILE[row][layer] * (0.96 + 0.08 * noise(seed + j));
            center + head.radius_m * radius * (sin * right + cos * up)
        });
        (ring, center, seed)
    };
    let mut old = ring_at(0).0;
    for row in 1..PROFILE.len() {
        let (ring, center, seed) = ring_at(row);
        geometry.band(old, ring, seed, |j| {
            // Thin flank emission is strongest along the limb. Leave
            // the face of the rock visible through the near side.
            let radial = (ring[j] + ring[(j + 1) % SIDES] - 2. * center).normalize();
            let limb = (1. - 1.35 * radial.dot(eye).abs()).max(0.);
            let strength = match row {
                1 => limb * [0., 0.23, 0.55][layer],
                2 => [1., 0.27 + 0.62 * limb, 0.46 + 0.54 * limb][layer],
                _ => 1.,
            };
            rgb * strength
        });
        old = ring;
    }
    old
}

fn shells(
    geometry: &mut Geometry,
    gas: &[&Parcel],
    head: AtmosphericSample,
    axis: DVec3,
    gain: f64,
    length_m: f64,
) {
    let (right, up) = axis.any_orthonormal_pair();
    let sections = sections(gas, head.elapsed_s);
    // Wait for the second section before joining the root to the history.
    if sections.len() < 2 {
        return;
    }
    // Three shells, two triangles per side and both windings per face.
    let vertices = 3 * 2 * 3 * SIDES * (sections.len() + PROFILE.len() - 2);
    geometry.positions.reserve(vertices);
    geometry.colors.reserve(vertices);
    geometry.uv.reserve(vertices);
    geometry.indices.reserve(2 * vertices);
    // Resample short wakes along the same path so the tip still spans
    // multiple rings when a single 100 µs interval exceeds the visible length.
    let speed = head.air_relative_velocity_m_s.length();
    let pitch_m = INTERVAL_S * speed;
    let pole = head.position_m - axis * head.radius_m;
    let neck_m = (0.65 * pitch_m)
        .min(1.3 * head.radius_m)
        .min(0.2 * length_m);
    let step = (length_m / (32. * pitch_m)).min(1.);
    let variation = step.sqrt().max(0.35);
    // Narrow gold core, bright amber mantle and a translucent copper edge.
    for (layer, (width, tint)) in [
        (0.25, DVec3::new(3.25, 1.33, 0.33)),
        (0.54, DVec3::new(1.42, 0.26, 0.037)),
        (0.91, DVec3::new(0.40, 0.045, 0.017)),
    ]
    .into_iter()
    .enumerate()
    {
        let mut last = sections[0].signal;
        let mut old = root(geometry, head, axis, layer, tint * (gain * last), neck_m);
        let layer_end = [1., 0.93, 0.84][layer];
        let mut previous_x = neck_m / length_m;
        for n in 1..=sections.len() {
            let index = n as f64 * step;
            let hi = index.ceil() as usize;
            let Some(b) = sections.get(hi) else { break };
            let a = &sections[hi - 1];
            let f = index - (hi - 1) as f64;
            let start = if a.bin == 0 {
                pole - axis * neck_m
            } else {
                a.center_m
            };
            let center = start.lerp(b.center_m, f);
            let x = (pole - center).dot(axis) / length_m;
            let edge = (previous_x + x) * 0.5;
            let (taper, _) = tip(x, head.elapsed_s, layer_end);
            // Sample emission at the facet midpoint to preserve narrow gaps.
            let (_, fade) = tip(edge, head.elapsed_s, layer_end);
            let radius = (a.radius_m + f * (b.radius_m - a.radius_m)) * taper;
            let signal = a.signal + f * (b.signal - a.signal);
            let seed = layer * 637 + n * 33;
            let ring: Ring = std::array::from_fn(|j| {
                let i = seed + j;
                let phase = 12. * head.elapsed_s - 0.84 * n as f64 + 6. * noise(i);
                let angle = std::f64::consts::TAU
                    * (j as f64 + 0.48 * (n % 2) as f64 + 0.173 * layer as f64 + 0.19 * noise(i))
                    / SIDES as f64;
                let (sin, cos) = angle.sin_cos();
                // Short wakes pack more rings per meter. Keep the facets
                // from folding into a stack of spikes at ignition.
                let jitter = -0.24 + 0.46 * noise(i + 245) + 0.12 * phase.sin();
                let spread = width * (1. + variation * jitter);
                let radial = (sin * right + cos * up) * spread;
                let offset = 0.78 * (noise(i + 72) - 0.5) * radius.min(0.6 * pitch_m * step);
                center + radius * radial + offset * axis
            });
            geometry.band(old, ring, seed, |j| {
                // Let individual facets dissolve at slightly different distances.
                let scatter = ((edge - 0.45) * 2.).clamp(0., 1.);
                let fleck = 1. - scatter * noise(seed + j + 83);
                tint * (gain * fade * fleck * 0.5 * (last + signal))
            });
            if x >= layer_end {
                break;
            }
            previous_x = x;
            old = ring;
            last = signal;
        }
    }
}

pub(super) fn build(
    parcels: &[Parcel],
    head: AtmosphericSample,
    eye_m: DVec3,
    profile: Profile,
    lod_r: [f64; 2],
    body: &Body,
) -> Option<Mesh> {
    let axis = head.air_relative_velocity_m_s.try_normalize()?;
    let pole = head.position_m - axis * head.radius_m;
    if profile.length_m <= 0. || profile.gain <= 0. {
        return None;
    }
    let range_r = eye_m.distance(head.position_m) / head.radius_m;
    let far = ((range_r - lod_r[0]) / (lod_r[1] - lod_r[0])).clamp(0., 1.);
    let disks = if far > 0. { parcels.len() } else { 0 };
    let mut geometry = Geometry {
        body: *body,
        eye_m,
        positions: Vec::with_capacity(4 * disks),
        colors: Vec::with_capacity(4 * disks),
        uv: Vec::with_capacity(4 * disks),
        indices: Vec::with_capacity(6 * disks),
    };
    let mut gas = Vec::with_capacity(if far < 1. { parcels.len() } else { 0 });
    for p in parcels.iter().rev() {
        let age_s = head.elapsed_s - p.birth_s;
        if far < 1. && p.kind == Kind::Gas {
            gas.push(p);
            if far == 0. {
                continue;
            }
        }
        let distance = (pole - p.center_m(age_s)).dot(axis).max(0.);
        let x = distance / profile.length_m;
        if x >= 1. {
            continue;
        }
        let (taper, fade) = tip(x, head.elapsed_s, 1.);
        let gain = profile.gain
            * fade
            * if p.kind == Kind::Grain {
                profile.grain_gain
            } else {
                1.
            };
        if far > 0. {
            geometry.disk(p, age_s, far * gain, taper);
        }
        if far < 1. && p.kind == Kind::Grain {
            geometry.grain(p, age_s, (1. - far) * gain);
        }
    }
    if !gas.is_empty() {
        shells(
            &mut geometry,
            &gas,
            head,
            axis,
            (1. - far) * profile.gain,
            profile.length_m,
        );
    }
    (!geometry.indices.is_empty()).then(|| geometry.finish())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        atmospheric_effects::{FlightHistory, wake::history},
        earth::BODY,
        meteor::effects::WAKE,
        simulation::entry::Timeline,
    };
    use apsinaut_physics::meteor_entry::ThermalModel;
    use bevy::mesh::VertexAttributeValues;

    #[test]
    fn age_bins_keep_the_core_steady_across_partial_cells() {
        let entry = Timeline::new(false, ThermalModel::TwoTemperature);
        let mut reference = None;
        // Sweep one complete 100 µs section at optical peak in 1 µs steps.
        // This crosses multiple 0.14 m deposit boundaries and an RK step.
        for i in -50..=50 {
            let t = 6.6875 + f64::from(i) * 1e-6;
            let parcels = history(&entry, t, WAKE);
            let gas: Vec<_> = parcels
                .iter()
                .rev()
                .filter(|p| p.kind == Kind::Gas)
                .collect();
            let bins = sections(&gas, t);
            assert_eq!(bins.len(), 160);
            assert!(bins.iter().enumerate().all(|(i, s)| s.bin == i));
            let first = reference.get_or_insert(bins[0].signal);
            // Allow 1% for midpoint sampling of the 2.5 ms decay and
            // the small ejecta share moving between adjacent bins.
            assert!((bins[0].signal / *first - 1.).abs() < 0.01);
        }
    }

    #[test]
    fn lod_crossfade_preserves_both_meshes_at_half_gain() {
        let entry = Timeline::new(false, ThermalModel::Ablation);
        let head = entry.sample(6.65625);
        let parcels = history(&entry, head.elapsed_s, WAKE);
        let colors = |range_r: f64| {
            let eye = head.position_m - DVec3::Y * (range_r * head.radius_m);
            let mesh = build(
                &parcels,
                head,
                eye,
                Profile::sample(&entry, head, WAKE),
                WAKE.lod_r,
                &BODY,
            )
            .unwrap();
            let VertexAttributeValues::Float32x4(rgb) =
                mesh.attribute(Mesh::ATTRIBUTE_COLOR).unwrap()
            else {
                unreachable!()
            };
            let mut totals = [0.; 2];
            for &[r, g, b, radius] in rgb {
                assert!(r.is_finite() && g.is_finite() && b.is_finite());
                totals[usize::from(radius > 0.)] += f64::from(r);
            }
            totals
        };
        let near = colors(35.);
        let far = colors(350.);
        let mid = colors(210.);
        assert_eq!(near[1], 0.);
        assert_eq!(far[0], 0.);
        // 1e-6 allows f32 rounding of the linear colors per vertex.
        assert!((mid[0] / near[0] - 0.5).abs() < 1e-6);
        assert!((mid[1] / far[1] - 0.5).abs() < 1e-6);
    }
}
