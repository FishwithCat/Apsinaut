import package::shaders::lighting::{globe_sun, natural, incident, regolith};
import bevy_pbr::render::{forward_io::VertexOutput, mesh_view_bindings::view};

// Body-fixed eye modulo 4096 m and reference radius in meters.
@group(constants::MATERIAL_BIND_GROUP) @binding(1) var<uniform> grain: vec4<f32>;

// Procedural triangular albedo patches. Integer periods divide the eye wrap.
fn dust(p: vec2<f32>) -> f32 {
    let side = step(1.0, dot(fract(p), vec2(1.0)));
    let cell = floor(p) % vec2(512.0);
    let seed = fract((dot(cell, vec2(123.0, 379.0)) + side * 171.0) / 512.0);
    return fract(seed * (seed + 7.1) * 13.0) - 0.5;
}

fn variation(p: vec3<f32>, up: vec3<f32>) -> f32 {
    return dot(up * up, vec3(dust(p.yz), dust(p.xz), dust(p.xy)));
}

@fragment
fn fragment(in: VertexOutput) -> @location(0) vec4<f32> {
    let sun = globe_sun(view.world_from_view);
    let offset = in.world_position.xyz;
    let up = normalize(view.world_position + offset);
    let meters = offset * grain.w;
    let normal = normalize(cross(dpdy(meters), dpdx(meters)));
    let horizon = smoothstep(-0.04, 0.02, dot(up, sun));
    let flux = incident(view.world_position + offset);
    let direct = max(0.0, dot(normal, sun));
    // Flat facets and restrained cool fill. Accentuate slope contrast in
    // distant views without changing crater depths or the collision mesh.
    let facing = dot(in.world_normal, sun);
    let grade = facing * inverseSqrt(facing * facing + 0.06 * 0.06);
    let relief = 1.0 + 0.35 * grade - 0.24 * smoothstep(0.0, 0.04, in.uv_b.y);
    let studio = vec3(0.83, 0.87, 1.0) * 0.21 + vec3(1.15, 1.13, 1.1) * direct;
    let reflected = regolith(direct, max(0.0,dot(normal,-normalize(offset))), horizon * flux);
    let light = select(studio, reflected, natural());
    var pigment = in.color.rgb;
    let range_m = length(meters);
    // Fade coarse orbital face colors toward a common dust palette as a
    // single albedo sample grows to fill the viewport.
    let local = 1.0 - smoothstep(2000.0, 20000.0, range_m);
    pigment = mix(pigment, vec3(0.30, 0.286, 0.27), 0.68 * local);
    if range_m < 3000.0 {
        let p = meters + grain.xyz;
        let broad = variation(p / 8.0, up) * (1.0 - smoothstep(700.0, 3000.0, range_m));
        let fine = variation(p * 2.0, up) * (1.0 - smoothstep(30.0, 180.0, range_m));
        pigment *= 1.0 + 0.16 * broad + 0.13 * fine;
    }
    return vec4(pigment * light * relief, 1.0);
}
