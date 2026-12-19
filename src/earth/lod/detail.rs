//! Conforming, camera-local refinement. Every edge decision depends only on
//! the two endpoints. Adjacent faces therefore reference the same midpoint.
use super::{DVec3, RADIUS_M, Site};
use crate::earth::dem::{MAX_ZOOM_M, OVERVIEW_M, Stream, smooth};
use std::collections::HashMap;

// Below this height projected spacing never exceeds the 46 m floor.
pub(super) const MIN_ZOOM_M: f64 = 46. / 0.034;

pub(super) type Triangle = (usize, [usize; 3]);

#[derive(Copy, Clone, Default)]
pub(super) struct Influence {
    pub weight: f32,
    pub water: f32,
}

pub(super) struct Detail<'a> {
    pub field: &'a Stream,
    pub center: DVec3,
    pub zoom: f64,
}

impl Detail<'_> {
    fn distance(&self, p: DVec3) -> f64 {
        self.center.distance(p.normalize() * RADIUS_M)
    }

    /// The outer support includes chords that cross the disk without any
    /// vertex inside it. Split long edges first to bound triangle aspect.
    fn split(&self, a: DVec3, b: DVec3) -> Option<(f64, f64)> {
        // Both patches touching a split edge must participate. Test the
        // chord itself against the support sphere used to admit patches.
        let (a, b) = if a.to_array() <= b.to_array() {
            (a, b)
        } else {
            (b, a)
        };
        let edge = b - a;
        let t = ((self.center - a).dot(edge) / edge.length_squared()).clamp(0., 1.);
        if (a + edge * t).distance_squared(self.center) > (OVERVIEW_M + 10_000.).powi(2) {
            return None;
        }
        let length = edge.length();
        let distance = self.distance(a + edge * 0.5);
        let projected = (0.034 * self.zoom).min(3200. + 0.008 * self.zoom);
        let spacing = 46_f64
            .max((0.08 * distance).min(4800. + 0.055 * distance))
            .max(projected);
        if length <= spacing {
            return None;
        }
        Some((length, smooth(1., 1.8, length / spacing)))
    }

    pub fn refine(
        &self,
        sites: &mut Vec<Site>,
        faces: &[Triangle],
    ) -> (Vec<Triangle>, Vec<Influence>) {
        let mut midpoints = HashMap::new();
        let mut triangles = Vec::with_capacity(faces.len());
        let mut pending = Vec::new();
        let mut parents = Vec::new();
        let original = sites.len();
        for &(id, ids) in faces {
            let [a, b, c] = ids.map(|i| sites[i].point);
            let reach = OVERVIEW_M + 10_000. + 4. * a.distance(b).max(a.distance(c));
            if a.distance_squared(self.center) > reach * reach {
                triangles.push((id, ids));
                continue;
            }
            pending.push(ids);
            while let Some(tri) = pending.pop() {
                let mut longest = 0.;
                let mut edge = None;
                for k in 0..3 {
                    let (i, j) = (tri[k], tri[(k + 1) % 3]);
                    if let Some((length, weight)) = self.split(sites[i].point, sites[j].point)
                        && length > longest
                    {
                        longest = length;
                        edge = Some((i, j, tri[(k + 2) % 3], weight));
                    }
                }
                let Some((i, j, k, w)) = edge else {
                    triangles.push((id, tri));
                    continue;
                };
                let m = *midpoints.entry((i.min(j), i.max(j))).or_insert_with(|| {
                    let (a, b) = (sites[i], sites[j]);
                    let m = sites.len();
                    sites.push(Site {
                        point: (a.point + b.point) * 0.5,
                        height: (a.height + b.height) * 0.5,
                        shelter: (a.shelter + b.shelter) * 0.5,
                    });
                    parents.push((i, j, w));
                    m
                });
                pending.push([i, m, k]);
                pending.push([m, j, k]);
            }
        }
        // Evaluate displacements after all connectivity decisions. A new site
        // starts on the *already displaced* parent edge, then acquires relief.
        let strength = 1. - smooth(400_000., MAX_ZOOM_M, self.zoom);
        let mut influence = vec![Influence::default(); sites.len()];
        for i in 0..sites.len() {
            let mut site = sites[i];
            if i < original
                && site.point.distance_squared(self.center) > (OVERVIEW_M + 10_000.).powi(2)
            {
                continue;
            }
            let radial = site.point.normalize();
            let p = radial * RADIUS_M;
            let (height, weight) = self.field.terrain(p, self.center.distance(p));
            let mix = weight * strength;
            let mut position = site.point.lerp(radial * (RADIUS_M + height), mix);
            let mut h = site.height + (height as f32 - site.height) * mix as f32;
            // Classify the measured sample before blending elevations.
            // Otherwise oceans over a coarse land face appear all at once
            // when the last trace of the previous relief disappears.
            let mut water = (1. - smooth(0.02, 0.6, height.abs())) as f32;
            if i >= original {
                let (a, b, t) = parents[i - original];
                let sea = (influence[a].water + influence[b].water) * 0.5;
                water = sea + (water - sea) * t as f32;
                let mid = (sites[a].point + sites[b].point) * 0.5;
                position = mid.lerp(position, t);
                let avg = (sites[a].height + sites[b].height) * 0.5;
                h = avg + (h - avg) * t as f32;
            }
            site.point = position;
            site.height = h;
            sites[i] = site;
            influence[i] = Influence {
                weight: mix as f32,
                water,
            };
        }
        (triangles, influence)
    }
}

/// Signed relief along the radial under the observer. The ray test uses
/// exactly the same triangles and vertices that are sent to the renderer.
pub(super) fn contact(sites: &[Site], triangles: &[Triangle], ray: DVec3) -> Option<f64> {
    triangles.iter().find_map(|&(_, ids)| {
        let [a, b, c] = ids.map(|i| sites[i].point);
        if a.cross(b).dot(ray) < 0. || b.cross(c).dot(ray) < 0. || c.cross(a).dot(ray) < 0. {
            return None;
        }
        let n = (b - a).cross(c - a);
        let denom = n.dot(ray);
        (denom > 0.).then(|| n.dot(a) / denom - RADIUS_M)
    })
}

/// Height bands are illustrative. Preserve the source material when only
/// partially refined. A zero-height sea is flat in the elevation product.
pub(super) fn tint(base: [f32; 4], sites: [Site; 3], weight: f32, latitude: f32) -> [f32; 4] {
    use bevy::math::Vec3;
    let h = sites.map(|v| v.height).iter().sum::<f32>() / 3.;
    let dry = Vec3::new(base[0], base[1], base[2]);
    let low = if base[3] < 0.5 {
        dry.lerp(Vec3::new(0.09, 0.27, 0.105), 0.65)
    } else {
        Vec3::new(0.12, 0.32, 0.13)
    };
    let snowline = (6440. - latitude * latitude * 1.32).max(1100.);
    let rock = Vec3::new(0.30, 0.235, 0.19);
    let color = low.lerp(rock, smooth(700., 3200., h as f64) as f32).lerp(
        Vec3::new(0.72, 0.81, 0.90),
        smooth(snowline as f64, (snowline + 900.) as f64, h as f64) as f32,
    );
    let rgb = dry.lerp(color, weight);
    [rgb.x, rgb.y, rgb.z, base[3]]
}
