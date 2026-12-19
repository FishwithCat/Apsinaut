//! Catalog order defines the common slot used by the scene, GPU and telescope.
use apsinaut_physics::BodyId;
use bevy::{
    math::{DMat3, DVec3},
    prelude::*,
};

pub const BODIES: &[Body] = &[crate::earth::BODY, crate::moon::BODY, crate::sun::BODY];

#[derive(Clone, Copy)]
pub enum Renderer {
    Terrain {
        globe: &'static [u8],
        install: fn(&mut App),
    },
    Star(crate::star::StarStyle),
}

/// Consume the scene selector before parsing positional coordinates.
pub fn select(args: &mut Vec<String>) -> Result<Body, String> {
    let selector = |arg: &String| arg == "--body" || arg.starts_with("--body=");
    let Some(i) = args.iter().position(selector) else {
        return Ok(BODIES[0]);
    };
    let (name, count) = match args[i].strip_prefix("--body=") {
        Some(name) => (name, 1),
        None => (args.get(i + 1).map_or("", String::as_str), 2),
    };
    let body = BODIES
        .iter()
        .copied()
        .find(|b| name.eq_ignore_ascii_case(b.name))
        .ok_or_else(|| {
            format!(
                "Expected --body followed by one of {}",
                BODIES.iter().map(|b| b.name).collect::<Vec<_>>().join(", ")
            )
        })?;
    args.drain(i..i + count);
    if args.iter().any(selector) {
        return Err("Select only one --body per scene".into());
    }
    Ok(body)
}

#[derive(Resource, Clone, Copy)]
pub struct Body {
    pub name: &'static str,
    pub radius_m: f64,
    /// Initial longitude, latitude (degrees east/north) and altitude (m).
    pub home: [f64; 3],
    pub start_utc: &'static str,
    pub globe_shots: &'static [crate::capture::GlobeShot],
    pub atmosphere: bool,
    pub id: BodyId,
    /// J2000 inertial to local axes, at simulation seconds since J2000 noon UTC.
    pub rotation: fn(f64) -> DMat3,
    pub renderer: Renderer,
    pub telescope_fov: f32,
}

impl Body {
    pub fn is_star(&self) -> bool {
        matches!(self.renderer, Renderer::Star(_))
    }

    pub fn targets(&self) -> impl Iterator<Item = (usize, &'static Body)> + use<> {
        let id = self.id;
        BODIES.iter().enumerate().filter(move |(_, b)| b.id != id)
    }

    /// Repeat the same tracking key to visit all bodies of that class.
    pub fn next_target(&self, current: Option<usize>, stars: bool) -> Option<usize> {
        let after = current.filter(|&i| BODIES[i].is_star() == stars);
        self.targets()
            .find(|&(i, b)| b.is_star() == stars && after.is_none_or(|j| i > j))
            .map(|(i, _)| i)
    }

    /// Body-centered, body-fixed meters. Longitudes and latitudes in radians,
    /// east and north positive. +Y north, +Z at (0,0), +X at (90° E,0).
    pub fn position_m(&self, lon: f64, lat: f64, height_m: f64) -> DVec3 {
        let (east, prime) = lon.sin_cos();
        let (north, equatorial) = lat.sin_cos();
        DVec3::new(equatorial * east, north, equatorial * prime) * (self.radius_m + height_m)
    }

    /// One reference radius per render unit. Subtract vertex origins in f64 first.
    pub fn render_position(&self, meters: DVec3) -> Vec3 {
        (meters / self.radius_m).as_vec3()
    }
}

/// Published by the active renderer for navigation, capture and telemetry.
#[derive(Resource)]
pub struct SurfaceState {
    pub ground_m: f64,
    pub waiting: bool,
    pub ready: bool,
    pub status: &'static str,
}

impl Default for SurfaceState {
    fn default() -> Self {
        Self {
            ground_m: 0.,
            waiting: false,
            ready: true,
            status: "Globe",
        }
    }
}

#[derive(SystemSet, Debug, Clone, PartialEq, Eq, Hash)]
pub struct RenderSurface;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tracking_visits_each_registered_target_except_the_observer() {
        for observer in BODIES {
            let mut seen = Vec::new();
            for stars in [true, false] {
                let mut current = None;
                while let Some(i) = observer.next_target(current, stars) {
                    assert_ne!(BODIES[i].id, observer.id);
                    assert_eq!(BODIES[i].is_star(), stars);
                    assert!(!seen.contains(&i));
                    seen.push(i);
                    current = Some(i);
                }
            }
            assert_eq!(seen.len(), BODIES.len() - 1);
        }
    }

    #[test]
    fn scene_selection_preserves_coordinates_and_rejects_ambiguity() {
        let args = |s: &str| s.split_whitespace().map(String::from).collect::<Vec<_>>();
        assert_eq!(select(&mut args("app")).unwrap().name, "Earth");
        assert!(select(&mut args("app --body sun")).unwrap().is_star());
        let mut lunar = args("app --land -20.08 9.62 --body moon");
        assert_eq!(select(&mut lunar).unwrap().name, "Moon");
        assert_eq!(lunar, args("app --land -20.08 9.62"));
        assert_eq!(
            select(&mut args("app --body=Moon")).unwrap().radius_m,
            1_737_400.
        );
        for invalid in [
            "app --body",
            "app --body unknown",
            "app --body earth --body=moon",
        ] {
            assert!(select(&mut args(invalid)).is_err());
        }
    }
}
