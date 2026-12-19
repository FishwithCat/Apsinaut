//! Global progressive mesh in body-fixed meters. Collapse selection is shared
//! across all patches so every copy of a boundary vertex moves identically.
mod patches;
pub(super) use patches::{PatchCache, View};
mod detail;
use super::{Body, Terrain};
use bevy::{
    asset::RenderAssetUsages, math::DVec3, prelude::*, render::render_resource::PrimitiveTopology,
};

#[derive(Clone, Copy, PartialEq)]
struct Site {
    point: DVec3,
    height: f32,
    shelter: f32,
}

#[derive(Clone, Copy)]
struct Collapse {
    source: usize,
    target: usize,
    scale_m: f64,
}

struct Face {
    corners: [usize; 3],
    color: [f32; 4],
}

#[derive(Resource)]
pub(super) struct Planet {
    pub body: Body,
    lift_m: fn(f64) -> f64,
    patches: Vec<patches::Patch>,
    batches: Vec<patches::Patch>,
    sites: Vec<Site>,
    faces: Vec<Face>,
    operations: Vec<Collapse>,
    min_focal_px: f64,
    morph: f64,
}

fn color(bytes: &[u8], alpha: f32) -> [f32; 4] {
    let mut rgba = Color::srgb_u8(bytes[0], bytes[1], bytes[2])
        .to_linear()
        .to_f32_array();
    rgba[3] = alpha;
    rgba
}

fn u32_at(bytes: &[u8], at: usize) -> usize {
    u32::from_le_bytes(bytes[at..at + 4].try_into().unwrap()) as usize
}

fn float_at(bytes: &[u8], at: usize) -> f32 {
    f32::from_le_bytes(bytes[at..at + 4].try_into().unwrap())
}

fn decode(body: Body, globe: &[u8]) -> (Vec<Site>, Vec<Face>, Vec<Collapse>) {
    assert_eq!(&globe[..4], b"LOD2");
    let n = u32_at(globe, 4);
    let count = u32_at(globe, 8);
    let total_faces = 2 * n - 4;
    let (vertices, rest) = globe[20..].split_at(n * 10);
    let (colors, rest) = rest.split_at(total_faces * 4);
    let (shell, ops) = rest.split_at(total_faces * 12);
    assert_eq!(ops.len(), count * 12);
    let mut sites = Vec::with_capacity(n);
    for v in vertices.as_chunks::<10>().0 {
        let [lon, lat] = [0, 4].map(|i| f64::from(float_at(v, i)));
        let height = i16::from_le_bytes([v[8], v[9]]);
        sites.push(Site {
            point: body.position_m(lon, lat, f64::from(height)),
            height: f32::from(height),
            shelter: 0.,
        });
    }
    let faces: Vec<_> = shell
        .as_chunks::<12>()
        .0
        .iter()
        .map(|t| [0, 4, 8].map(|i| u32_at(t, i)))
        .zip(colors.as_chunks::<4>().0.iter())
        .map(|(corners, c)| Face {
            corners,
            color: color(c, f32::from(c[3])),
        })
        .collect();
    let operations: Vec<_> = ops
        .as_chunks::<12>()
        .0
        .iter()
        .map(|op| Collapse {
            source: u32_at(op, 0),
            target: u32_at(op, 4),
            scale_m: f64::from(float_at(op, 8)),
        })
        .collect();
    (sites, faces, operations)
}

/// Reuse the global collapse sequence for the distant Earth or Moon. No
/// regional DEM cache, procedural terrain or visual height exaggeration.
pub(crate) fn companion_mesh(body: Body) -> Mesh {
    let globe = match body.frame {
        apsinaut_physics::SurfaceFrame::Earth => crate::earth::dem::Stream::GLOBE,
        apsinaut_physics::SurfaceFrame::Moon => crate::moon::Lola::GLOBE,
    };
    let (sites, faces, operations) = decode(body, globe);
    // About 32k flat-colored triangles for a disk up to ~400 pixels across.
    let mut indices: Vec<_> = (0..sites.len()).collect();
    for op in operations
        .iter()
        .take(sites.len().saturating_sub(16_000))
        .rev()
    {
        indices[op.source] = indices[op.target];
    }
    let mut positions = Vec::new();
    let mut colors = Vec::new();
    for face in faces {
        let [a, b, c] = face.corners.map(|i| indices[i]);
        if a == b || b == c || c == a {
            continue;
        }
        for i in [a, b, c] {
            positions.push(body.render_position(sites[i].point).to_array());
            colors.push(face.color);
        }
    }
    Mesh::new(
        PrimitiveTopology::TriangleList,
        RenderAssetUsages::RENDER_WORLD,
    )
    .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, positions)
    .with_inserted_attribute(Mesh::ATTRIBUTE_COLOR, colors)
}

impl Planet {
    pub fn load<T: Terrain>(body: Body) -> Self {
        let globe = T::GLOBE;
        let (mut sites, faces, operations) = decode(body, globe);
        // Measure shelter on the source surface once. Recomputing it from
        // the current neighbors would make lighting jump at every collapse.
        let heights: Vec<_> = sites
            .iter()
            .map(|s| s.height + T::lift_m(s.height as f64) as f32)
            .collect();
        let shelter = super::shelter(&heights, faces.iter().map(|f| f.corners), |a, b| {
            sites[a].point.distance(sites[b].point) as f32
        });
        for (site, value) in sites.iter_mut().zip(shelter) {
            site.shelter = value;
        }
        Self {
            body,
            lift_m: T::lift_m,
            patches: patches::partition(&sites, &faces, &operations, 750_000.),
            batches: patches::partition(&sites, &faces, &operations, 2_500_000.),
            sites,
            faces,
            operations,
            min_focal_px: f64::from(float_at(globe, 12)),
            morph: f64::from(float_at(globe, 16)),
        }
    }

    /// Traverse from coarse to fine. Once an edge has collapsed its entire
    /// fan uses the survivor's final index, including any further collapses.
    fn select(&self, eye: DVec3, focal_px: f64) -> Selection {
        let mut indices: Vec<_> = (0..self.sites.len()).collect();
        let mut moving = Vec::new();
        let focal = focal_px.max(self.min_focal_px);
        for &Collapse {
            source,
            target,
            scale_m,
        } in self.operations.iter().rev()
        {
            let distance2 = self.sites[source].point.distance_squared(eye);
            let start = focal * scale_m;
            if distance2 >= (start * self.morph).powi(2) {
                indices[source] = indices[target];
            } else if distance2 > start * start {
                let t = (distance2.sqrt() / start - 1.) / (self.morph - 1.);
                moving.push((source, target, t * t * (3. - 2. * t)));
            }
        }
        Selection { indices, moving }
    }

    /// Resolve collapses and continuous morphs once for the whole visible set.
    fn surface(&self, eye: DVec3, focal_px: f64, zoom: f64) -> (Selection, Vec<Site>) {
        let selection = self.select(eye, focal_px);
        let relief = relief_weight(zoom);
        let mut sites = self.sites.clone();
        if relief > 0. {
            for site in &mut sites {
                let lift = (self.lift_m)(f64::from(site.height)) * relief;
                if lift != 0. {
                    site.point += site.point.normalize() * lift;
                    site.height += lift as f32;
                }
            }
        }
        for &(i, j, t) in &selection.moving {
            let (a, b) = (sites[i], sites[j]);
            sites[i] = Site {
                point: a.point.lerp(b.point, t),
                height: a.height + (b.height - a.height) * t as f32,
                shelter: a.shelter + (b.shelter - a.shelter) * t as f32,
            };
        }

        (selection, sites)
    }

    fn emit<T: Terrain>(
        &self,
        origin: DVec3,
        sites: &[Site],
        triangles: &[detail::Triangle],
        influence: &[detail::Influence],
    ) -> Mesh {
        let points: Vec<_> = sites
            .iter()
            .map(|site| self.body.render_position(site.point - origin))
            .collect();
        let n = triangles.len() * 3;
        let mut positions = Vec::with_capacity(n);
        let mut colors = Vec::with_capacity(n);
        let mut lighting = Vec::with_capacity(n);
        let mut uv = Vec::with_capacity(n);
        let mut slopes = Vec::with_capacity(n);
        for &(index, ids) in triangles {
            let face = &self.faces[index];
            let p = ids.map(|i| points[i]);
            let [a, b, c] = p;
            // Near the end of a collapse two distinct f64 corners can
            // coincide in the vertex buffer. Omit the zero-area pair.
            if a == b || b == c || a == c {
                continue;
            }
            // Solve the height gradient once per face. Screen derivatives
            // of kilometer-scale heights lose precision near the ground.
            let [x, y, z] = ids.map(|i| sites[i].height);
            let dx = (b - a) * self.body.radius_m as f32;
            let dy = (c - a) * self.body.radius_m as f32;
            let cross = dx.cross(dy);
            let slope = (dy.cross(cross) * (x - y) + cross.cross(dx) * (x - z))
                / cross.length_squared().max(1e-12);
            slopes.extend([slope.to_array(); 3]);

            let detail = ids.map(|i| influence.get(i).copied().unwrap_or_default());
            let weight = detail.iter().map(|d| d.weight).sum::<f32>() / 3.;
            let mut color = if weight > 0. {
                let latitude = sites[ids[0]].point.normalize().y.asin().abs().to_degrees() as f32;
                let height = (x + y + z) / 3.;
                T::tint(face.color, height, weight, latitude)
            } else {
                face.color
            };
            for d in detail {
                uv.push([0., d.weight]);
                color[3] = face.color[3] + (d.water - face.color[3]) * d.weight;
                colors.push(color);
            }
            positions.extend(p.map(|v| v.to_array()));
            let shelter = ids.map(|i| sites[i].shelter).iter().sum::<f32>() / 3.;
            lighting.extend(ids.map(|i| [sites[i].height, shelter]));
        }

        Mesh::new(
            PrimitiveTopology::TriangleList,
            RenderAssetUsages::RENDER_WORLD,
        )
        .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, positions)
        .with_inserted_attribute(Mesh::ATTRIBUTE_COLOR, colors)
        .with_inserted_attribute(Mesh::ATTRIBUTE_UV_1, lighting)
        .with_inserted_attribute(Mesh::ATTRIBUTE_UV_0, uv)
        .with_inserted_attribute(Mesh::ATTRIBUTE_NORMAL, slopes)
    }
}

fn relief_weight(altitude_m: f64) -> f64 {
    let t = ((altitude_m - 20_000.) / 100_000.).clamp(0., 1.);
    t * t * (3. - 2. * t)
}

struct Selection {
    indices: Vec<usize>,
    moving: Vec<(usize, usize, f64)>,
}

impl Selection {
    fn face(&self, face: &Face) -> Option<[usize; 3]> {
        let ids = face.corners.map(|i| self.indices[i]);
        let [a, b, c] = ids;
        (a != b && b != c && a != c).then_some(ids)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::earth::{BODY, RADIUS_M, dem::Stream, position_m};
    use std::collections::HashSet;
    use std::sync::OnceLock;

    fn globe() -> &'static Planet {
        static PLANET: OnceLock<Planet> = OnceLock::new();
        PLANET.get_or_init(|| Planet::load::<Stream>(BODY))
    }

    fn eye(lon: f64, lat: f64, h: f64) -> DVec3 {
        position_m(lon.to_radians(), lat.to_radians(), h)
    }

    fn verify(selection: &Selection) -> usize {
        let planet = globe();
        let mut edges = HashSet::new();
        let mut points: Vec<_> = planet.sites.iter().map(|s| s.point).collect();
        let mut in_motion = vec![false; points.len()];
        for &(i, j, t) in &selection.moving {
            assert_eq!(selection.indices[j], j);
            points[i] = points[i].lerp(points[j], t);
            in_motion[i] = true;
        }
        let active = selection
            .indices
            .iter()
            .enumerate()
            .filter(|&(i, &v)| i == v)
            .count();
        let mut count = 0;
        for ids in planet.faces.iter().filter_map(|face| selection.face(face)) {
            assert!(ids.iter().filter(|&&i| in_motion[i]).count() <= 1);
            let [a, b, c] = ids;
            for edge in [(a, b), (b, c), (c, a)] {
                assert!(edges.insert(edge), "Duplicate directed edge {edge:?}");
            }
            let [p, q, r] = ids.map(|i| points[i]);
            assert!((q - p).cross(r - p).dot(p) > 0., "Inverted face {ids:?}");
            count += 1;
        }
        assert!(edges.iter().all(|&(a, b)| edges.contains(&(b, a))));
        assert_eq!(count, 2 * active - 4);
        count
    }

    #[test]
    fn ocean_coordinates_stay_fixed_across_render_origins() {
        let period = DVec3::splat(4096.);
        for (lon, lat) in [(110.95113, 19.60392), (180., 0.), (0., 90.), (0., -90.)] {
            let point = eye(lon, lat, 0.);
            for offset in [DVec3::new(14., 1.8, -7.), DVec3::new(-27., 8., 32.)] {
                let origin = point + offset;
                let local = crate::earth::ocean_origin(origin) + (point - origin).as_vec3();
                let delta = local.as_dvec3() - point;
                let error = delta - period * (delta / period).round();
                // 1 mm covers f32 addition and rounding within one 4096 m period,
                // and is less than 1/400 of the smallest wave facet.
                assert!(error.length() < 0.001, "{lon}, {lat}: {error}");
            }
        }
    }

    #[test]
    fn closed_at_poles_dateline_and_equator() {
        let globe = globe();
        let focal = 400. / 21_f64.to_radians().tan();
        for (lon, lat, h) in [
            (180., 66., 400_000.),
            (0., 90., 1_500_000.),
            (-90., -90., 1_500_000.),
            (81., 12., 900_000.),
            (23., 19., 14_800_000.),
            (110.95113, 19.60392, 8.),
        ] {
            let selection = globe.select(eye(lon, lat, h), focal);
            assert!(!selection.moving.is_empty());
            assert!(verify(&selection) < globe.faces.len());
        }
    }

    fn view_at(center: DVec3, zoom: f64) -> View {
        View {
            center,
            zoom,
            focal_px: 1042.,
            forward: -center.normalize(),
            half_angle: 0.65,
        }
    }

    #[test]
    fn zoom_reuses_patches_and_invalidates_changed_elevations() {
        let planet = globe();
        let center = eye(23., 19., 0.);
        let mut cache = PatchCache::default();
        let mut field = Stream::flat(center, 100.);
        let first = cache.update(planet, view_at(center, 8.), &field);
        assert!(!first.changes.is_empty());
        assert!(first.changes.len() < planet.patches.len());
        let again = cache.update(planet, view_at(center, 8.), &field);
        assert!(again.changes.is_empty());
        assert_eq!(first.eye, again.eye);
        let higher = cache.update(planet, view_at(center, 9.), &field);
        assert!(higher.changes.len() < first.changes.len());
        // One meter of eye motion should leave the same terrain underneath.
        // Allow 1 mm for chord sag on the two fine triangles.
        assert!((higher.eye.distance(first.eye) - 1.).abs() < 0.001);
        field = Stream::flat(center, 350.);
        field.revision += 1;
        let changed = cache.update(planet, view_at(center, 9.), &field);
        assert!(!changed.changes.is_empty());
        assert!((changed.eye.distance(higher.eye) - 250.).abs() < 0.001);
    }

    #[test]
    fn rendered_edges_join_across_cached_patches_and_lod_changes() {
        for (lon, lat) in [(180., 66.), (0., 90.), (0., -90.), (0., 0.)] {
            let center = eye(lon, lat, 0.);
            check_edges(globe(), &Stream::flat(center, 100.), lon, lat);
        }
    }

    fn check_edges(planet: &Planet, field: &impl Terrain, lon: f64, lat: f64) {
        use std::collections::HashMap;
        let center = planet
            .body
            .position_m(lon.to_radians(), lat.to_radians(), 0.);
        let mut cache = PatchCache::default();
        let mut meshes = HashMap::new();
        for zoom in [8., 9., 2000., 400_000., 649_999., 650_001., 8.] {
            // Inspect the full downward hemisphere. A narrow camera may
            // legitimately cull a neighboring patch inside the test disk.
            let view = View {
                half_angle: std::f64::consts::FRAC_PI_2,
                ..view_at(center, zoom)
            };
            let frame = cache.update(planet, view, field);
            for (id, mesh) in frame.changes {
                if let Some(m) = mesh {
                    meshes.insert(id, m);
                } else {
                    meshes.remove(&id);
                }
            }
            let mut edges = HashSet::new();
            for mesh in meshes.values() {
                let points = mesh
                    .attribute(Mesh::ATTRIBUTE_POSITION)
                    .unwrap()
                    .as_float3()
                    .unwrap();
                for face in points.as_chunks::<3>().0 {
                    for i in 0..3 {
                        let a = face[i].map(f32::to_bits);
                        let b = face[(i + 1) % 3].map(f32::to_bits);
                        if a != b && !edges.remove(&(b, a)) {
                            assert!(
                                edges.insert((a, b)),
                                "duplicate edge at {lon}, {lat}, {zoom}: {face:?}"
                            );
                        }
                    }
                }
            }
            // Only culled terrain may have an open boundary. Within the
            // inner 300 km of the detail disk, copies must match exactly
            // even after narrowing coordinates to the GPU representation.
            assert!(!meshes.is_empty());
            for (a, b) in edges {
                let distance = |bits: [u32; 3]| {
                    Vec3::from_array(bits.map(f32::from_bits)).length()
                        * planet.body.radius_m as f32
                };
                assert!(
                    distance(a).min(distance(b)) > 300_000.,
                    "crack at {lon}, {lat}, {zoom}"
                );
            }
        }
    }

    #[test]
    fn lunar_lod_and_touchdown_follow_the_signed_mesh() {
        use crate::moon::{BODY as MOON, Lola};
        let planet = Planet::load::<Lola>(MOON);
        let field = Lola::default();
        for (lon, lat) in [
            (180., 0.),
            (0., 90.),
            (0., -90.),
            (-20.08, 9.62),
            (-22.125, 9.625),
        ] {
            check_edges(&planet, &field, lon, lat);
            let center = MOON.position_m(lon.to_radians(), lat.to_radians(), 0.);
            let height = crate::landing::EYE_M;
            let (mesh, actual) = landing_mesh(&planet, center, &field, height);
            // 2 mm covers f32 rounding of offsets for signed multi-km relief.
            let clearance = rendered_clearance(&mesh, actual, MOON.radius_m);
            assert!(
                (clearance - height).abs() < 0.002,
                "{lon} {lat} {clearance}"
            );
            // The triangle can span up to one edge of a 1:1 local slope.
            let ground = actual.length() - MOON.radius_m - height;
            assert!(
                (ground - field.elevation(center, 0., Lola::REFINEMENT.min_edge_m).0).abs()
                    < Lola::REFINEMENT.min_edge_m
            );
        }
    }

    #[test]
    fn lunar_touchdown_tracks_submeter_facets_across_a_rebase() {
        use crate::moon::{BODY as MOON, Lola};
        let planet = Planet::load::<Lola>(MOON);
        let field = Lola::default();
        let mut cache = PatchCache::default();
        let mut meshes = std::collections::HashMap::new();
        let lat = 9.62_f64.to_radians();
        let point = |east_m: f64| {
            let lon = -20.08_f64.to_radians() + east_m / (MOON.radius_m * lat.cos());
            MOON.position_m(lon, lat, 0.)
        };
        let height = crate::landing::EYE_M;
        // The first 2 m of travel reuse the mesh. Beyond 3 m all patches
        // move together to keep the eye within the 12 m fine-detail disk.
        for (east, anchor) in [(0., 0.), (2., 0.), (3.5, 3.5), (5., 3.5)] {
            let frame = cache.update(&planet, view_at(point(east), height), &field);
            assert_eq!(cache.origin, point(anchor));
            for (id, mesh) in frame.changes {
                if let Some(m) = mesh {
                    meshes.insert(id, m);
                } else {
                    meshes.remove(&id);
                }
            }
            let mesh = relative_mesh(
                meshes.values(),
                MOON.render_position(cache.origin - frame.eye),
            );
            // 2 mm allows for f32 offsets on the 3.4 km deep crater slope.
            assert!((rendered_clearance(&mesh, frame.eye, MOON.radius_m) - height).abs() < 0.002);
        }
    }

    #[test]
    fn refinement_is_local_and_reversible() {
        let globe = globe();
        let focal = 400. / 21_f64.to_radians().tan();
        let location = eye(110.95113, 19.60392, 400_000.);
        let close = globe.select(location, focal);
        let away = globe.select(-location, focal);
        let returning = globe.select(location, focal);
        let high = globe.select(eye(110.95113, 19.60392, 40_000_000.), focal);
        let low_res = globe.select(location, 600.);
        let local_faces = |s: &Selection| {
            globe
                .faces
                .iter()
                .filter(|f| globe.sites[f.corners[0]].point.distance(location) < 2_000_000.)
                .filter_map(|f| s.face(f))
                .count()
        };
        assert!(local_faces(&close) > local_faces(&away));
        assert!(local_faces(&close) > local_faces(&high));
        assert!(local_faces(&close) > local_faces(&low_res));
        // Stateless selection returns exactly the same indices and weights.
        assert_eq!(close.indices, returning.indices);
        assert_eq!(close.moving, returning.moving);
    }

    #[test]
    fn continuous_through_old_switch_heights() {
        let globe = globe();
        let focal = 400. / 21_f64.to_radians().tan();
        let mut counts = vec![];
        for h in [4_999_999., 5_000_001., 5_499_999., 5_500_001.] {
            let selected = globe.select(eye(83., 29., h), focal);
            counts.push(globe.faces.iter().filter_map(|f| selected.face(f)).count());
        }
        // At most a handful of edges should finish morphing within two
        // meters of travel at this range. An entire level swap fails.
        assert!(counts[0].abs_diff(counts[1]) < 10 && counts[2].abs_diff(counts[3]) < 10);
    }

    fn landing_mesh(
        planet: &Planet,
        center: DVec3,
        field: &impl Terrain,
        zoom: f64,
    ) -> (Mesh, DVec3) {
        let mut cache = PatchCache::default();
        let frame = cache.update(planet, view_at(center, zoom), field);
        let offset = planet.body.render_position(cache.origin - frame.eye);
        let meshes = frame.changes.iter().filter_map(|(_, m)| m.as_ref());
        (relative_mesh(meshes, offset), frame.eye)
    }

    fn relative_mesh<'a>(meshes: impl Iterator<Item = &'a Mesh>, offset: Vec3) -> Mesh {
        let mut vertices = Vec::new();
        for mesh in meshes {
            let points = mesh
                .attribute(Mesh::ATTRIBUTE_POSITION)
                .unwrap()
                .as_float3()
                .unwrap();
            vertices.extend(
                points
                    .iter()
                    .map(|p| (Vec3::from_array(*p) + offset).to_array()),
            );
        }
        Mesh::new(PrimitiveTopology::TriangleList, default())
            .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, vertices)
    }

    #[test]
    fn lateral_descent_tracks_cached_slopes_through_a_rebase() {
        let lat = 66.25_f64.to_radians();
        let point = |east_m: f64| {
            position_m(
                179.75_f64.to_radians() + east_m / (RADIUS_M * lat.cos()),
                lat,
                0.,
            )
        };
        // The two-post synthetic tiles interpolate across the date line,
        // producing a slope instead of a constant ground correction.
        let field = Stream::synthetic(point(0.), |west| if west < 0 { 2000. } else { 0. });
        let mut cache = PatchCache::default();
        let mut meshes = std::collections::HashMap::new();
        let mut last_ground = 0.;
        for (east, height, rebuild) in [
            (0., 60., true),
            (120., 30., false),
            (140., 8., true),
            (240., 1.8, false),
        ] {
            let frame = cache.update(globe(), view_at(point(east), height), &field);
            assert_eq!(!frame.changes.is_empty(), rebuild);
            for (id, mesh) in frame.changes {
                if let Some(m) = mesh {
                    meshes.insert(id, m);
                } else {
                    meshes.remove(&id);
                }
            }
            let offset = BODY.render_position(cache.origin - frame.eye);
            let mesh = relative_mesh(meshes.values(), offset);
            // A millimeter allows for f32 subtraction at a 1 km elevation.
            assert!((rendered_clearance(&mesh, frame.eye, RADIUS_M) - height).abs() < 0.001);
            let ground = frame.eye.length() - RADIUS_M - height;
            assert!(ground > last_ground);
            last_ground = ground;
        }
    }

    fn rendered_clearance(mesh: &Mesh, actual: DVec3, radius_m: f64) -> f64 {
        let positions = mesh
            .attribute(Mesh::ATTRIBUTE_POSITION)
            .unwrap()
            .as_float3()
            .unwrap();
        let ray = actual.normalize();
        // Measure the radial intersection independently on the final
        // GPU vertices. Only consider triangles facing the camera.
        positions
            .as_chunks::<3>()
            .0
            .iter()
            .find_map(|face| {
                let [a, b, c] = face.map(|p| Vec3::from_array(p).as_dvec3() * radius_m);
                if [a.cross(b), b.cross(c), c.cross(a)]
                    .iter()
                    .any(|n| n.dot(ray) < 0.)
                {
                    return None;
                }
                let n = (b - a).cross(c - a);
                (n.dot(ray) > 0.).then(|| -n.dot(a) / n.dot(ray))
            })
            .expect("A triangle must lie under the camera")
    }

    #[test]
    fn refined_sphere_is_closed_during_descent() {
        let planet = globe();
        for (lon, lat, zoom) in [
            (180., 66., 2000.),
            (-43.164, -22.957, 10000.),
            (0., 90., 1.8),
            (0., -90., 1.8),
        ] {
            let center = eye(lon, lat, 0.);
            let field = Stream::flat(center, 123.);
            let mut sites = planet.sites.clone();
            let selection = planet.select(eye(lon, lat, zoom), 1042.);
            for &(i, j, t) in &selection.moving {
                sites[i].point = sites[i].point.lerp(sites[j].point, t);
            }
            let faces: Vec<_> = planet
                .faces
                .iter()
                .enumerate()
                .filter_map(|(id, f)| selection.face(f).map(|tri| (id, tri)))
                .collect();
            let before = faces.len();
            let patch = detail::Detail {
                field: &field,
                radius_m: RADIUS_M,
                center,
                zoom,
            };
            let (after, _) = patch.refine(&mut sites, &faces);
            assert!(after.len() > before);
            let mut edges = HashSet::new();
            for (_, [a, b, c]) in after {
                for edge in [(a, b), (b, c), (c, a)] {
                    assert!(edges.insert(edge));
                }
                let [x, y, z] = [a, b, c].map(|i| sites[i].point);
                assert!(
                    (y - x).cross(z - x).dot(x) > 0.,
                    "Inverted refined face at {lon} {lat}"
                );
            }
            assert!(edges.iter().all(|&(a, b)| edges.contains(&(b, a))));
        }
    }

    #[test]
    fn landing_follows_the_visible_surface() {
        let planet = globe();
        let height = crate::landing::EYE_M;
        for (lon, lat, ground) in [
            (180., 66., 1200.),
            (0., 90., 0.),
            (0., -90., 2700.),
            (-43.164, -22.957, -10.),
        ] {
            let p = eye(lon, lat, 0.);
            let field = Stream::flat(p, ground);
            let (mesh, actual) = landing_mesh(planet, p, &field, height);
            // At <46 m edge length, spherical chord sag and f32 rounding
            // total less than a millimeter at the observer.
            assert!(
                (actual.length() - RADIUS_M - height - f64::from(ground)).abs() < 0.001,
                "{lon}, {lat} surface {}",
                actual.length() - RADIUS_M - height
            );
            assert!((rendered_clearance(&mesh, actual, RADIUS_M) - height).abs() < 0.001);
        }
    }

    #[test]
    #[ignore = "reads real Copernicus blocks from the cache or S3"]
    fn copernicus_landings() {
        use crate::earth::dem::Region;
        let planet = globe();
        let h = crate::landing::EYE_M;
        for (lon, lat, source) in [
            (86.925_f64, 27.9881_f64, "GLO-30"),
            (-43.164, -22.957, "GLO-30"),
            (46.36, 39.8, "GLO-90"),
            (180., 66., "GLO-30"),
            (0., -90., "GLO-30"),
        ] {
            let p = position_m(lon.to_radians(), lat.to_radians(), 0.);
            let region = Region::load(p);
            let measured = region.height(p, 0.).unwrap();
            let field = Stream::loaded(region);
            assert_eq!(field.status(p), source);
            let (mesh, actual) = landing_mesh(planet, p, &field, h);
            let interpolated = actual.length() - RADIUS_M - h;
            let clearance = rendered_clearance(&mesh, actual, RADIUS_M);
            println!(
                "{lon} {lat} {source} raster {measured:.2} mesh {interpolated:.2} clearance {clearance:.6}"
            );
            // The summit sample can miss the actual peak by multiple posts.
            if lon == 86.925 {
                assert!((8500.0..8900.0).contains(&measured));
            }
            // Allow one local triangle of horizontal error on a 1:1 slope.
            assert!((interpolated - f64::from(measured)).abs() < 46.);
            // The camera must follow even very steep facets to within 1 mm.
            assert!((clearance - h).abs() < 0.001);
        }
    }

    #[test]
    fn clearance_above_rendered_triangles() {
        let earth = globe();
        for (lon, lat) in [
            (110.95113_f64, 19.60392_f64),
            (83., 29.),
            (180., 66.),
            (0., 90.),
            (0., -90.),
        ] {
            let nominal = position_m(lon.to_radians(), lat.to_radians(), 8.);
            let (mesh, actual) = landing_mesh(
                earth,
                nominal.normalize() * RADIUS_M,
                &Stream::default(),
                8.,
            );
            let distance = rendered_clearance(&mesh, actual, RADIUS_M);
            // Allow 5 cm for f32 rounding on the largest regional faces
            // whose corners can be more than 100 km from this ray.
            assert!(
                (distance - 8.).abs() < 0.05,
                "{lon}, {lat} clearance {distance}"
            );
        }
    }

    #[test]
    fn morph_edges_join_exactly_and_relief_returns_to_scale() {
        let earth = globe();
        let op = earth
            .operations
            .iter()
            .find(|op| op.scale_m > 100. && op.scale_m < 200.)
            .unwrap();
        let start = op.scale_m * 1000.;
        let eye = |fraction: f64| {
            earth.sites[op.source].point + DVec3::Y * (start * (1. + fraction * (earth.morph - 1.)))
        };
        let before = earth.select(eye(-0.01), 1000.);
        let middle = earth.select(eye(0.5), 1000.);
        let after = earth.select(eye(1.01), 1000.);
        assert_eq!(before.indices[op.source], op.source);
        assert_eq!(after.indices[op.source], after.indices[op.target]);
        let (_, _, t) = middle
            .moving
            .iter()
            .find(|&&(i, _, _)| i == op.source)
            .unwrap();
        // The cubic midpoint is exactly half. Allow f64 cancellation
        // from subtracting Earth-centered positions in the range test.
        assert!((t - 0.5).abs() < 1e-11);
        assert_eq!(relief_weight(8.), 0.);
        assert_eq!(relief_weight(70_000.), 0.5);
        assert_eq!(relief_weight(400_000.), 1.);
    }

    #[test]
    #[ignore = "Wenchang DEM fixture and wall-clock measurements"]
    fn descent_cost() {
        use std::time::Instant;
        crate::earth::dem::prepare_wenchang();
        let planet = globe();
        let point = |east_m: f64| {
            let lat = 19.60392_f64.to_radians();
            position_m(
                110.95113_f64.to_radians() + east_m / (RADIUS_M * lat.cos()),
                lat,
                0.,
            )
        };
        let start = Instant::now();
        let field = Stream::wenchang_fixture(point(0.));
        println!("Load {:?}, {}", start.elapsed(), field.status(point(0.)));
        assert_eq!(field.status(point(0.)), "GLO-30");
        for (height, descent, speed) in [
            (12000., 500., 1500.),
            (1200., 100., 300.),
            (60., 8., 12.),
            (1200., 100., 0.),
        ] {
            let mut cache = PatchCache::default();
            let mut times = Vec::new();
            let mut uploads = Vec::new();
            for i in 0..=120 {
                let t = f64::from(i) / 60.;
                let view = view_at(point(t * speed), height - t * descent);
                let start = Instant::now();
                let frame = cache.update(planet, view, &field);
                if i > 0 {
                    times.push(start.elapsed().as_secs_f64() * 1000.);
                    uploads.push(
                        frame
                            .changes
                            .iter()
                            .filter_map(|(_, m)| m.as_ref())
                            .map(Mesh::count_vertices)
                            .sum::<usize>(),
                    );
                }
            }
            times.sort_by(f64::total_cmp);
            uploads.sort();
            println!(
                "{height} m, {speed} m/s: CPU median {:.2} ms p95 {:.2} ms max {:.2} ms; vertices median {} mean {}",
                times[59],
                times[113],
                times[119],
                uploads[59],
                uploads.iter().sum::<usize>() / 120
            );
        }
    }
}
