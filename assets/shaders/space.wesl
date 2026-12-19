import bevy_pbr::render::{forward_io::VertexOutput, mesh_view_bindings::view};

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
    let altitude = max(0.0, length(cross(ray, view.world_position)) - 1.0);
    let glow = exp(-altitude * 50.0) * vec3(0.06, 0.29, 0.65)
             + exp(-altitude * 9.0) * vec3(0.005, 0.032, 0.105);
    let field = stars(ray, 150.0) * 0.6 + stars(ray, 245.0) * 0.25;
    return vec4(vec3(0.002, 0.005, 0.015) + field * vec3(0.7, 0.86, 1.0) + glow, 1.0);
}
