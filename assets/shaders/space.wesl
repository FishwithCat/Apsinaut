import package::shaders::lighting::{globe_sun, natural};
import package::shaders::atmosphere::{atmosphere, EARTH_RADIUS, sky_background};
import bevy_pbr::render::{forward_io::VertexOutput, mesh_view_bindings::view};

@group(constants::MATERIAL_BIND_GROUP) @binding(0) var<uniform> has_atmosphere: u32;

// Sample a sparse field in direction space to avoid seams at the poles.
fn stars(ray: vec3<f32>, scale: f32) -> f32 {
    let grid = ray * scale;
    var cell = fract(floor(grid) * vec3(0.1031, 0.1030, 0.0973));
    cell += dot(cell, cell.yzx + 33.33);
    let seed = fract((cell.x + cell.y) * cell.z);
    let r = length(fract(grid) - 0.5);
    return smoothstep(0.955, 1.0, seed) * exp(-r * r * 78.0);
}

@fragment
fn fragment(in: VertexOutput) -> @location(0) vec4<f32> {
    let ray = normalize(in.world_position.xyz - view.world_position);
    let sun = globe_sun(view.world_from_view);
    let field = stars(ray, 150.0) * 0.6 + stars(ray, 245.0) * 0.25;
    var space = vec3(0.002, 0.005, 0.015) + field * vec3(0.7, 0.86, 1.0);
    if has_atmosphere == 0u {
        let disk = 1.0 - smoothstep(0.0041, 0.0052, length(ray - sun));
        return vec4(space + select(vec3(0.0), vec3(16.0,15.5,14.8) * disk, natural()), 1.0);
    }
    if natural() {
        space = sky_background(view.world_position * EARTH_RADIUS,ray,sun,space);
    } else {
        space *= smoothstep(4500.0,42000.0,(length(view.world_position)-1.0)*EARTH_RADIUS);
    }
    let distance = length(in.world_position.xyz - view.world_position) * EARTH_RADIUS;
    return vec4(atmosphere(view.world_position * EARTH_RADIUS, ray, distance, sun, space), 1.0);
}
