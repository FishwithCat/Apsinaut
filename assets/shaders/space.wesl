import package::shaders::lighting::{globe_sun, natural, night_reference, observer, sky_data};
import package::shaders::atmosphere::{atmosphere, EARTH_RADIUS};
import bevy_pbr::render::{forward_io::{Vertex, VertexOutput, decompress_vertex}, mesh_view_bindings::view};

@group(constants::MATERIAL_BIND_GROUP) @binding(3) var stars: texture_2d<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(4) var sky_sampler: sampler;
@group(constants::MATERIAL_BIND_GROUP) @binding(5) var milky_way: texture_2d<f32>;

// NASA SVS celestial maps. J2000 +X is 0h RA, +Y is 6h, +Z is north.
// RA increases left from the center. At a pole every longitude is equivalent.
fn sky_uv(ray: vec3<f32>) -> vec2<f32> {
    let d = mat3x3(sky_data.ix.xyz,sky_data.iy.xyz,sky_data.iz.xyz) * ray;
    let equator = length(d.xy);
    var ra = 0.0;
    if equator > 0.0 { ra = atan2(d.y,d.x); }
    return vec2(0.5 - ra / 6.28318531, 0.5 - atan2(d.z,equator) / 3.14159265);
}

// Center the backdrop on the camera and place it at reverse-Z infinity.
// No finite sky radius can hide a distant object.
@vertex
fn vertex(input: Vertex) -> VertexOutput {
    let v = decompress_vertex(input,input.instance_index);
    var out: VertexOutput;
    let direction = (view.view_from_world * vec4(v.position,0.0)).xyz;
    out.position = view.clip_from_view * vec4(direction,1.0);
    out.position.z = 0.0;
    out.world_position = vec4(v.position,0.0);
    return out;
}

@fragment
fn fragment(in: VertexOutput) -> @location(0) vec4<f32> {
    let has_atmosphere = sky_data.bodies[observer()].eye.w > 0.5;
    let ray = normalize(in.world_position.xyz);
    let sun = globe_sun(view.world_from_view);
    let uv = sky_uv(ray);
    let points = textureSampleLevel(stars,sky_sampler,uv,0.0).rgb;
    let galaxy = textureSampleLevel(milky_way,sky_sampler,uv,0.0).rgb;
    // The maps encode display colors, not calibrated flux. Normalize once
    // to the night reference. Only filter out unresolved atlas texels when
    // zooming beyond map resolution. Exposure is applied after compositing.
    let resolved = 1.0 - smoothstep(3.0,12.0,view.clip_from_view[1][1]);
    let starlight = resolved * (points + galaxy);
    var space = (vec3(0.0008,0.0015,0.0035) + starlight) * night_reference();
    if !natural() {
        space = vec3(0.002,0.005,0.015) + resolved * 0.12 * (points + 0.12 * galaxy);
    }
    if !has_atmosphere { return vec4(space,1.0); }
    let eye = view.world_position * EARTH_RADIUS;
    let distance = length(eye) + 2.0 * EARTH_RADIUS;
    return vec4(atmosphere(eye,ray,distance,sun,space), 1.0);
}
