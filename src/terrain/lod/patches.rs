//! Each partition has stable face ownership. A face keeps its patch as its corners
//! collapse, so the same source face is never drawn by two patches.
use super::{Collapse, Face, Planet, Site, Terrain, detail, relief_weight};
use crate::terrain::{MAX_ZOOM_M, OVERVIEW_M};
use bevy::{math::DVec3, prelude::*};
use std::collections::BTreeMap;

const LOCAL_RADIUS_M: f64 = 128.;

pub(super) struct Patch {
    faces: Vec<usize>,
    center: DVec3,
    radius: f64,
}

pub(super) fn partition(
    sites: &[Site],
    faces: &[Face],
    ops: &[Collapse],
    width_m: f64,
) -> Vec<Patch> {
    let mut target: Vec<_> = (0..sites.len()).collect();
    for op in ops {
        target[op.source] = op.target;
    }
    // Cartesian bins have no special longitude seam or polar cells.
    let mut bins = BTreeMap::<[i32; 3], Vec<usize>>::new();
    for (id, face) in faces.iter().enumerate() {
        let center = face
            .corners
            .map(|i| sites[i].point)
            .into_iter()
            .sum::<DVec3>()
            / 3.;
        bins.entry((center / width_m).floor().as_ivec3().to_array())
            .or_default()
            .push(id);
    }
    bins.into_values()
        .map(|ids| {
            let center = ids
                .iter()
                .flat_map(|&id| faces[id].corners)
                .map(|i| sites[i].point)
                .sum::<DVec3>()
                / (3 * ids.len()) as f64;
            // Include every possible survivor, even on the far side of a bin
            // boundary. Interpolated edges remain in the same bounding sphere.
            let mut radius2 = 0_f64;
            for &id in &ids {
                for mut i in faces[id].corners {
                    loop {
                        radius2 = radius2.max(center.distance_squared(sites[i].point));
                        if target[i] == i {
                            break;
                        }
                        i = target[i];
                    }
                }
            }
            Patch {
                faces: ids,
                center,
                radius: radius2.sqrt() + 20_000.,
            }
        })
        .collect()
}

/// SI meters in body-fixed axes. The subpoint lies on the reference sphere. The cone
/// encloses the entire perspective frustum including its corners.
#[derive(Clone, Copy, PartialEq)]
pub(crate) struct View {
    pub center: DVec3,
    pub zoom: f64,
    pub focal_px: f64,
    pub forward: DVec3,
    pub half_angle: f64,
}

impl View {
    fn visible(self, patch: &Patch, radius_m: f64) -> bool {
        let up = self.center / radius_m;
        let delta = patch.center - self.center;
        // Always retain the terrain under the observer for ground contact.
        if delta.length_squared() <= patch.radius.powi(2) {
            return true;
        }
        // Tangents from the eye and from a mountain peak to an inner
        // sphere. Allow for depressed land, mesh chords and lifted summits.
        let inner = radius_m - 15_000.;
        let tangent = |r: f64| (r * r - inner * inner).sqrt();
        let reach = tangent(radius_m + self.zoom + 10_000.) + tangent(radius_m + 15_000.);
        let v = delta - up * self.zoom;
        let radius = patch.radius + 10_000.;
        if v.length_squared() > (reach + radius).powi(2) {
            return false;
        }
        let depth = v.dot(self.forward);
        let (sin, cos) = self.half_angle.sin_cos();
        depth >= -radius && v.cross(self.forward).length() * cos - depth * sin <= radius
    }
}

// Compare the actual retained geometry, including morph and relief. A
// change in a different patch never invalidates this mesh.
#[derive(Default, PartialEq)]
struct Input {
    sites: Vec<Site>,
    triangles: Vec<detail::Triangle>,
    detail: Option<(DVec3, f64, u64)>,
}

struct Resident {
    input: Input,
    // Keep the displaced surface under the observer for ray tests between
    // mesh updates. The original input only describes the coarse triangles.
    refined: Option<(Vec<Site>, Vec<detail::Triangle>)>,
    ground: Option<f64>,
    sampled_at: DVec3,
}

#[derive(Default)]
pub(crate) struct PatchCache {
    resident: Vec<Option<Resident>>,
    pub origin: DVec3,
    remap: Vec<usize>,
    scratch: Input,
}

pub(crate) struct Frame {
    pub eye: DVec3,
    pub changes: Vec<(usize, Option<Mesh>)>,
}

impl PatchCache {
    /// Mesh positions use one shared origin. A zoom changes the eye offset
    /// uniform without changing any cached vertex. Rebase all resident
    /// patches together to keep shared edges bit-identical.
    pub fn update<T: Terrain>(&mut self, planet: &Planet, view: View, field: &T) -> Frame {
        let radius_m = planet.body.radius_m;
        // Coalesce distant draws. The partition only changes ownership,
        // never selection, geometry or the shared vertex origin.
        let patches = if view.zoom < MAX_ZOOM_M {
            &planet.patches
        } else {
            &planet.batches
        };
        let mut changes = Vec::new();
        for id in patches.len()..self.resident.len() {
            if self.resident[id].is_some() {
                changes.push((id, None));
            }
        }
        self.resident.resize_with(patches.len(), || None);
        self.remap.resize(planet.sites.len(), usize::MAX);
        let anchored = field.revision().is_some() && view.zoom <= detail::MIN_ZOOM_M;
        let rebase_distance = if anchored {
            LOCAL_RADIUS_M
        } else {
            (view.zoom * 0.1).max(LOCAL_RADIUS_M)
        };
        let rebase = self.origin.distance(view.center) > rebase_distance;
        if rebase {
            self.origin = view.center;
        }
        let up = view.center / radius_m;
        let nominal = view.center + up * view.zoom;
        // Below the sampling floor a 128 m move stays well inside the
        // full-resolution disk (46 / 0.08 = 575 m). Anchor *all* patches
        // together, including their base collapse morphs. Visibility and
        // ground contact still use the actual eye on every frame.
        let (center, zoom) = if anchored {
            (self.origin, detail::MIN_ZOOM_M)
        } else {
            (view.center, view.zoom)
        };
        let selection_eye = center + center / radius_m * zoom;
        let (selection, sites) = planet.surface(selection_eye, view.focal_px, zoom);
        let mut ground = None;
        let mut touched = Vec::new();
        for (id, patch) in patches.iter().enumerate() {
            let slot = &mut self.resident[id];
            if !view.visible(patch, radius_m) {
                if slot.take().is_some() {
                    changes.push((id, None));
                }
                continue;
            }
            let input = &mut self.scratch;
            input.triangles.clear();
            input.sites.clear();
            for &index in &patch.faces {
                let Some(ids) = selection.face(&planet.faces[index]) else {
                    continue;
                };
                let local = ids.map(|i| {
                    if self.remap[i] == usize::MAX {
                        self.remap[i] = input.sites.len();
                        input.sites.push(sites[i]);
                        touched.push(i);
                    }
                    self.remap[i]
                });
                input.triangles.push((index, local));
            }
            for i in touched.drain(..) {
                self.remap[i] = usize::MAX;
            }
            if input.triangles.is_empty() {
                if slot.take().is_some() {
                    changes.push((id, None));
                }
                continue;
            }
            let near = patch.center.distance(center) <= patch.radius + OVERVIEW_M;
            input.detail = field
                .revision()
                .filter(|_| near && zoom < MAX_ZOOM_M)
                .map(|revision| (center, zoom, revision));
            if let Some(resident) = slot
                && !rebase
                && resident.input == *input
            {
                // A lateral move can cross a slope or a patch boundary.
                if resident.sampled_at != view.center {
                    resident.ground = if let Some((sites, triangles)) = &resident.refined {
                        detail::contact(sites, triangles, up, radius_m)
                    } else if near && input.detail.is_none() {
                        detail::contact(&input.sites, &input.triangles, up, radius_m)
                    } else {
                        None
                    };
                    resident.sampled_at = view.center;
                }
                ground = ground.or(resident.ground);
                continue;
            }
            let build = |vertices: &[Site],
                         triangles: &[detail::Triangle],
                         influence: &[detail::Influence]| {
                let contact = if near {
                    detail::contact(vertices, triangles, up, radius_m)
                } else {
                    None
                };
                (
                    planet.emit::<T>(self.origin, vertices, triangles, influence),
                    contact,
                )
            };
            let mut refined = None;
            let (mesh, contact) = if let Some((center, zoom, _)) = input.detail {
                let mut vertices = input.sites.clone();
                let (triangles, influence) = detail::Detail {
                    field,
                    radius_m,
                    center,
                    zoom,
                }
                .refine(&mut vertices, &input.triangles);
                let result = build(&vertices, &triangles, &influence);
                if anchored && patch.center.distance(center) <= patch.radius + LOCAL_RADIUS_M {
                    refined = Some((vertices, triangles));
                }
                result
            } else {
                build(&input.sites, &input.triangles, &[])
            };
            ground = ground.or(contact);
            changes.push((id, (mesh.count_vertices() > 0).then_some(mesh)));
            let next = Resident {
                input: std::mem::take(input),
                refined,
                ground: contact,
                sampled_at: view.center,
            };
            if let Some(old) = slot.replace(next) {
                *input = old.input;
            }
        }
        let correction = ground.unwrap_or_default() * (1. - relief_weight(view.zoom));
        Frame {
            eye: nominal + up * correction,
            changes,
        }
    }
}
