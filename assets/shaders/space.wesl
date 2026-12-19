import package::shaders::lighting::{globe_sun, natural, sky_data};
import package::shaders::atmosphere::{atmosphere, EARTH_RADIUS};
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
    // Keep point sources small in the telescope. The field is illustrative.
    let zoom = max(1.0,view.clip_from_view[1][1] / 2.605);
    let inertial = mat3x3(sky_data.ix.xyz,sky_data.iy.xyz,sky_data.iz.xyz) * ray;
    let direction = select(ray,inertial,natural());
    let field = stars(direction, 150.0 * zoom) * 0.6 + stars(direction, 245.0 * zoom) * 0.25;
    var space = vec3(0.002, 0.005, 0.015) + field * vec3(0.7, 0.86, 1.0);
    let eye = view.world_position * EARTH_RADIUS;
    if has_atmosphere != 0u {
        let altitude = smoothstep(4500.0,42000.0,length(eye)-EARTH_RADIUS);
        let night = 1.0-smoothstep(-0.18,0.01,dot(normalize(eye),sun));
        space *= max(altitude,select(0.0,night,natural()));
    }
    // Ray-sphere silhouette. The angular radius satisfies sin(a) = R/D.
    // Take derivatives before branching so the edge stays one pixel wide.
    let solar = sky_data.eye_sun;
    let radial = length(cross(ray,solar.xyz)) / solar.w;
    let pixel = 0.5 * fwidth(radial);
    if natural() && dot(ray,solar.xyz) > 0.0 {
        let disk = 1.0 - smoothstep(1.0-pixel,1.0+pixel,radial);
        let glow = 0.12 * exp(-0.45 * radial) + 0.016 * exp(-0.08 * radial);
        // Shorter exposure through the telescope resolves the solar limb.
        let mu = sqrt(max(0.0,1.0-radial*radial));
        let photosphere = vec3(1.25,1.04,0.75) * (0.42 + 0.58 * mu);
        let filtered = smoothstep(2.0,8.0,zoom);
        let light = mix(vec3(16.0,15.5,14.8),photosphere,filtered);
        let glare = vec3(1.0,0.76,0.46) * glow * (1.0 - 0.84 * filtered);
        space = mix(space + glare,light,disk);
    }
    if has_atmosphere == 0u { return vec4(space,1.0); }
    let distance = length(in.world_position.xyz - view.world_position) * EARTH_RADIUS;
    return vec4(atmosphere(eye,ray,distance,sun,space), 1.0);
}
