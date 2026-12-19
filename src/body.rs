//! One selected body per scene. A renderer can install the shared terrain
//! pipeline or supply its own systems and materials (e.g. an emitting star).
use bevy::{math::DVec3, prelude::*};

const BODIES: [Body; 2] = [crate::earth::BODY, crate::moon::BODY];

/// Consume the scene selector before parsing positional coordinates.
pub fn select(args: &mut Vec<String>) -> Result<Body, String> {
    let selector = |arg: &String| arg == "--body" || arg.starts_with("--body=");
    let Some(i) = args.iter().position(selector) else {
        return Ok(crate::earth::BODY);
    };
    let (name, count) = match args[i].strip_prefix("--body=") {
        Some(name) => (name, 1),
        None => (args.get(i + 1).map_or("", String::as_str), 2),
    };
    let body = BODIES
        .into_iter()
        .find(|b| name.eq_ignore_ascii_case(b.name))
        .ok_or_else(|| {
            format!(
                "Expected --body followed by one of {}",
                BODIES.map(|b| b.name).join(", ")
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
    pub frame: apsinaut_physics::SurfaceFrame,
    pub install: fn(&mut App),
}

impl Body {
    pub fn companion(&self) -> Body {
        match self.frame {
            apsinaut_physics::SurfaceFrame::Earth => crate::moon::BODY,
            apsinaut_physics::SurfaceFrame::Moon => crate::earth::BODY,
        }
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
    fn scene_selection_preserves_coordinates_and_rejects_ambiguity() {
        let args = |s: &str| s.split_whitespace().map(String::from).collect::<Vec<_>>();
        assert_eq!(select(&mut args("app")).unwrap().name, "Earth");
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
