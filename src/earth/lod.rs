//! Progressive Earth mesh. One index space covers both the Wenchang inset
//! and the rest of the sphere. Positions are f64 meters from Earth's center
//! along Wenchang east, up and south, including in globe mode.
mod detail;
use super::{RADIUS_M, dem::Stream, position_m, terrain_lift_m};
use bevy::{
    asset::RenderAssetUsages,
    math::{DMat3, DVec3},
    prelude::*,
    render::render_resource::PrimitiveTopology,
};

#[derive(Clone, Copy)]
struct Site {
    point: DVec3,
    shore: f32,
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

pub(super) struct Planet {
    frame: DMat3,
    sites: Vec<Site>,
    faces: Vec<Face>,
    local_colors: Vec<[f32; 4]>,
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

impl Planet {
    pub fn load() -> Self {
        let patch = include_bytes!("../../assets/earth/wenchang.bin");
        let globe = include_bytes!("../../assets/earth/globe.bin");
        assert_eq!(&globe[..4], b"LOD1");
        let [local_count, local_faces, extra, count] = [4, 8, 12, 16].map(|i| u32_at(globe, i));
        assert_eq!(u32_at(patch, 0), local_count);
        let n = local_count + extra;
        let total_faces = 2 * n - 4;
        let (vertices, triangles) = patch[4..].split_at(local_count * 16);
        let (outside, rest) = globe[28..].split_at(extra * 10);
        let (colors, rest) = rest.split_at(total_faces * 4);
        let (shell, ops) = rest.split_at((total_faces - local_faces) * 12);
        assert_eq!(triangles.len(), local_faces * 11);
        assert_eq!(ops.len(), count * 12);

        let lon = 110.95113_f64.to_radians();
        let up = position_m(lon, 19.60392_f64.to_radians(), 0.) / RADIUS_M;
        let east = DVec3::new(lon.cos(), 0., -lon.sin());
        let frame = DMat3::from_cols(east, up, east.cross(up));
        let mut sites = Vec::with_capacity(n);
        for v in vertices.as_chunks::<16>().0.iter() {
            let [x, y, z] = [0, 4, 8].map(|i| f64::from(float_at(v, i)));
            sites.push(Site {
                point: DVec3::new(x, y + RADIUS_M, z),
                shore: float_at(v, 12),
                height: 0.,
                shelter: 0.,
            });
        }
        for v in outside.as_chunks::<10>().0.iter() {
            let [lon, lat] = [0, 4].map(|i| f64::from(float_at(v, i)));
            let h = f64::from(i16::from_le_bytes([v[8], v[9]]));
            sites.push(Site {
                point: frame.transpose() * position_m(lon, lat, h),
                shore: 0.,
                height: 0.,
                shelter: 0.,
            });
        }
        let mut local_colors = Vec::with_capacity(local_faces);
        let local = triangles.as_chunks::<11>().0.iter().map(|t| {
            let h = i16::from_le_bytes([t[9], t[10]]);
            local_colors.push(color(&t[6..], -f32::from(h)));
            [0, 2, 4].map(|i| u16::from_le_bytes([t[i], t[i + 1]]) as usize)
        });
        let outer = shell
            .as_chunks::<12>()
            .0
            .iter()
            .map(|t| [0, 4, 8].map(|i| u32_at(t, i)));
        let faces: Vec<_> = local
            .chain(outer)
            .zip(colors.as_chunks::<4>().0.iter())
            .map(|(corners, c)| Face {
                corners,
                color: color(c, f32::from(c[3])),
            })
            .collect();
        // Measure shelter on the source surface once. Recomputing it from
        // the current neighbors would make lighting jump at every collapse.
        for site in &mut sites {
            site.height = (site.point.length() - RADIUS_M).max(0.) as f32;
        }
        let heights: Vec<_> = sites
            .iter()
            .map(|s| s.height + terrain_lift_m(s.height as f64) as f32)
            .collect();
        let shelter = super::shelter(&heights, faces.iter().map(|f| f.corners), |a, b| {
            sites[a].point.distance(sites[b].point) as f32
        });
        for (site, value) in sites.iter_mut().zip(shelter) {
            site.shelter = value;
        }
        let operations = ops
            .as_chunks::<12>()
            .0
            .iter()
            .map(|op| Collapse {
                source: u32_at(op, 0),
                target: u32_at(op, 4),
                scale_m: f64::from(float_at(op, 8)),
            })
            .collect();
        Self {
            frame,
            sites,
            faces,
            local_colors,
            operations,
            min_focal_px: f64::from(float_at(globe, 20)),
            morph: f64::from(float_at(globe, 24)),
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

    /// Blend from sea-level zoom in orbit to clearance above the actual
    /// triangle under the camera. A radial ray intersects one convex cone
    /// on the closed fine mesh. The surface is planar inside that cone.
    pub fn orbit_eye(&self, nominal: DVec3) -> DVec3 {
        let weight = 1. - relief_weight(nominal.length() - RADIUS_M);
        if weight == 0. {
            return nominal;
        }
        let direction = nominal.normalize();
        let ray = self.frame.transpose() * direction;
        for face in &self.faces {
            let [a, b, c] = face.corners.map(|i| self.sites[i].point);
            if a.cross(b).dot(ray) < 0. || b.cross(c).dot(ray) < 0. || c.cross(a).dot(ray) < 0. {
                continue;
            }
            let normal = (b - a).cross(c - a);
            let height = normal.dot(a) / normal.dot(ray) - RADIUS_M;
            return nominal + direction * (weight * height);
        }
        unreachable!("Missing radial intersection on the closed Earth mesh")
    }

    /// Map Earth-fixed, camera-relative meters to launch axes. Reduce the
    /// origin in f64 before narrowing. The wave lattice repeats every 4096 m
    /// on each axis (see ocean.wesl), including across the date line.
    pub(super) fn ocean_from_eye(&self, eye: DVec3) -> Mat4 {
        let rotation = self.frame.transpose();
        let origin = (rotation * eye).rem_euclid(DVec3::splat(4096.));
        Mat4::from_mat3_translation(rotation.as_mat3(), origin.as_vec3())
    }

    /// Globe eye is Earth-fixed. Ascent eye is in the launch frame,
    /// relative to Earth's center. Subtract the latter before narrowing.
    pub fn mesh(
        &self,
        camera_m: DVec3,
        focal_px: f64,
        ascent: bool,
        stream: &Stream,
        zoom: f64,
    ) -> (Mesh, DVec3) {
        let eye = if ascent {
            camera_m
        } else {
            self.frame.transpose() * camera_m
        };
        // Oblique views show long, nearly edge-on silhouettes. Use a
        // tighter error budget there than in the nadir globe view.
        let selection = self.select(eye, if ascent { 2.5 * focal_px } else { focal_px });
        let detail = (!ascent && zoom < super::dem::MAX_ZOOM_M && stream.enabled()).then(|| {
            detail::Detail {
                field: stream,
                center: eye.normalize() * RADIUS_M,
                zoom,
                frame: self.frame,
            }
        });
        self.render(eye, &selection, ascent, detail)
    }

    fn render(
        &self,
        mut eye: DVec3,
        selection: &Selection,
        ascent: bool,
        detail: Option<detail::Detail>,
    ) -> (Mesh, DVec3) {
        let relief = relief_weight(eye.length() - RADIUS_M);
        let mut sites = self.sites.clone();
        for (i, site) in sites.iter_mut().enumerate() {
            if selection.indices[i] == i {
                let lift = terrain_lift_m(f64::from(site.height)) * relief;
                site.point += site.point.normalize() * lift;
                site.height += lift as f32;
            }
        }
        for &(i, j, t) in &selection.moving {
            let (a, b) = (sites[i], sites[j]);
            sites[i] = Site {
                point: a.point.lerp(b.point, t),
                height: a.height + (b.height - a.height) * t as f32,
                shore: a.shore + (b.shore - a.shore) * t as f32,
                shelter: a.shelter + (b.shelter - a.shelter) * t as f32,
            };
        }
        // The scripted ascent horizon stays inside the launch rim.
        let faces = if ascent {
            &self.faces[..self.local_colors.len()]
        } else {
            &self.faces
        };
        let active: Vec<_> = faces
            .iter()
            .enumerate()
            .filter_map(|(id, face)| selection.face(face).map(|tri| (id, tri)))
            .collect();
        let (triangles, influence) = if let Some(patch) = detail {
            let result = patch.refine(&mut sites, active);
            let ray = eye.normalize();
            if let Some(surface) = detail::contact(&sites, &result.0, ray) {
                let correction = surface * (1. - relief_weight(patch.zoom));
                eye = ray * (RADIUS_M + patch.zoom + correction);
            }
            result
        } else {
            (active, Vec::new())
        };
        let latitude = (self.frame * eye.normalize())
            .y
            .clamp(-1., 1.)
            .asin()
            .to_degrees()
            .abs() as f32;
        let mut points = vec![Vec3::ZERO; sites.len()];
        for (i, site) in sites.iter().enumerate() {
            if i < selection.indices.len() && selection.indices[i] != i {
                continue;
            }
            let corrected = site.point;
            points[i] = if ascent {
                (corrected - eye).as_vec3()
            } else {
                super::render_position(self.frame * (corrected - eye))
            };
        }

        let mut positions = Vec::new();
        let mut colors = Vec::new();
        let mut lighting = Vec::new();
        let mut uv = Vec::new();
        let mut slopes = Vec::new();
        for (index, ids) in triangles {
            let face = &faces[index];
            let p = ids.map(|i| points[i]);
            let [a, b, c] = p;
            let size = (b - a).cross(c - a).length().sqrt();
            if ascent {
                uv.extend(ids.map(|i| [sites[i].shore, size]));
                colors.extend([self.local_colors[index]; 3]);
            } else {
                // Solve the height gradient once per face. Screen derivatives
                // of kilometer-scale heights lose precision near the ground.
                let [x, y, z] = ids.map(|i| sites[i].height);
                let dx = (b - a) * RADIUS_M as f32;
                let dy = (c - a) * RADIUS_M as f32;
                let cross = dx.cross(dy);
                let slope = (dy.cross(cross) * (x - y) + cross.cross(dx) * (x - z))
                    / cross.length_squared().max(1e-12);
                slopes.extend([slope.to_array(); 3]);
                let local = index < self.local_colors.len();
                let detail = ids.map(|i| influence.get(i).copied().unwrap_or_default());
                let weight = detail.iter().map(|d| d.weight).sum::<f32>() / 3.;
                let material = if weight > 0. {
                    detail::tint(face.color, ids.map(|i| sites[i]), weight, latitude)
                } else {
                    face.color
                };
                for (i, d) in ids.into_iter().zip(detail) {
                    let mut color = material;
                    if local && weight == 0. {
                        uv.push(sites[i].point.xz().as_vec2().to_array());
                        let shore = sites[i].shore.abs();
                        color[3] = if color[3] > 0.5 { 1. + shore } else { -shore };
                    } else {
                        // Beyond the baked paint, UV.y carries DEM coverage.
                        // Interpolated alpha traces the new shoreline.
                        uv.push([1e7, d.weight]);
                        color[3] += (d.water - color[3]) * d.weight;
                    }
                    colors.push(color);
                }
            }
            positions.extend(p.map(|v| v.to_array()));
            let shelter = ids.map(|i| sites[i].shelter).iter().sum::<f32>() / 3.;
            lighting.extend(ids.map(|i| [sites[i].height, shelter]));
        }
        let mesh = Mesh::new(
            PrimitiveTopology::TriangleList,
            RenderAssetUsages::RENDER_WORLD,
        )
        .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, positions)
        .with_inserted_attribute(Mesh::ATTRIBUTE_COLOR, colors)
        .with_inserted_attribute(Mesh::ATTRIBUTE_UV_1, lighting)
        .with_inserted_attribute(Mesh::ATTRIBUTE_UV_0, uv);
        let mesh = if ascent {
            mesh.with_computed_flat_normals()
        } else {
            mesh.with_inserted_attribute(Mesh::ATTRIBUTE_NORMAL, slopes)
        };
        (mesh, self.frame * eye)
    }

    #[cfg(test)]
    pub fn full_patch(&self) -> Mesh {
        let exact = Selection {
            indices: (0..self.sites.len()).collect(),
            moving: vec![],
        };
        self.render(DVec3::Y * RADIUS_M, &exact, true, None).0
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
    use std::collections::HashSet;
    use std::sync::OnceLock;

    fn globe() -> &'static Planet {
        static PLANET: OnceLock<Planet> = OnceLock::new();
        PLANET.get_or_init(Planet::load)
    }

    fn eye(lon: f64, lat: f64, h: f64) -> DVec3 {
        globe().frame.transpose() * position_m(lon.to_radians(), lat.to_radians(), h)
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
        let planet = globe();
        let period = DVec3::splat(4096.);
        for (lon, lat) in [(110.95113, 19.60392), (180., 0.), (0., 90.), (0., -90.)] {
            let sample = eye(lon, lat, 0.);
            let point = planet.frame * sample;
            for offset in [DVec3::new(14., 1.8, -7.), DVec3::new(-27., 8., 32.)] {
                let origin = point + offset;
                let local = planet
                    .ocean_from_eye(origin)
                    .transform_point3((point - origin).as_vec3());
                let delta = local.as_dvec3() - sample;
                let error = delta - period * (delta / period).round();
                // 1 mm covers f32 matrix rounding within one 4096 m period,
                // and is less than 1/400 of the smallest wave facet.
                assert!(error.length() < 0.001, "{lon}, {lat}: {error}");
            }
        }
    }

    #[test]
    fn closed_at_poles_dateline_and_patch_boundary() {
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
            globe.faces[..globe.local_colors.len()]
                .iter()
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

    fn rendered_clearance(mesh: &Mesh, actual: DVec3) -> f64 {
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
                let [a, b, c] = face.map(|p| Vec3::from_array(p).as_dvec3() * RADIUS_M);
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
            let field = Stream::flat(planet.frame * center, 123.);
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
                center,
                zoom,
                frame: planet.frame,
            };
            let (after, _) = patch.refine(&mut sites, faces);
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
            let p = planet.frame * eye(lon, lat, 0.);
            let field = Stream::flat(p, ground);
            let nominal = planet.orbit_eye(p.normalize() * (RADIUS_M + height));
            let (mesh, actual) = planet.mesh(nominal, 1042., false, &field, height);
            // At <46 m edge length, spherical chord sag and f32 rounding
            // total less than a millimeter at the observer.
            assert!(
                (actual.length() - RADIUS_M - height - f64::from(ground)).abs() < 0.001,
                "{lon}, {lat} surface {}",
                actual.length() - RADIUS_M - height
            );
            assert!((rendered_clearance(&mesh, actual) - height).abs() < 0.001);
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
            let nominal = planet.orbit_eye(p.normalize() * (RADIUS_M + h));
            let (mesh, actual) = planet.mesh(nominal, 1042., false, &field, h);
            let interpolated = actual.length() - RADIUS_M - h;
            let clearance = rendered_clearance(&mesh, actual);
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
            let actual = earth.orbit_eye(nominal);
            let mesh = earth.mesh(actual, 1042., false, &Stream::default(), 8.).0;
            let distance = rendered_clearance(&mesh, actual);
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
}
