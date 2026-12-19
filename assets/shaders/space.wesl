import package::shaders::lighting::{globe_sun, natural, sky_data};
import package::shaders::atmosphere::{atmosphere, EARTH_RADIUS};
import bevy_pbr::render::{forward_io::{Vertex, VertexOutput, decompress_vertex}, mesh_view_bindings::view};

@group(constants::MATERIAL_BIND_GROUP) @binding(0) var<uniform> has_atmosphere: u32;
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
    let ray = normalize(in.world_position.xyz);
    let sun = globe_sun(view.world_from_view);
    let uv = sky_uv(ray);
    let points = textureSampleLevel(stars,sky_sampler,uv,0.0).rgb;
    let galaxy = textureSampleLevel(milky_way,sky_sampler,uv,0.0).rgb;
    // The narrow telescope exposes for a bright disk. Suppress unresolved
    // atlas pixels before magnification makes them look like extended objects.
    let wide = 1.0 - smoothstep(3.0,12.0,view.clip_from_view[1][1]);
    var dark = select(0.12,1.0,natural());
    if natural() {
        let to_sun = normalize(sky_data.bodies[u32(sky_data.info.y)].eye.xyz);
        dark *= 1.0 - smoothstep(0.75,0.99,dot(ray,to_sun));
        // On an airless body, sunlit ground also limits dark adaptation.
        // The eye is in active body radii. Fade this term out in orbit.
        if has_atmosphere == 0u {
            let ground = 1.0 - smoothstep(1.01,1.1,length(view.world_position));
            let day = smoothstep(0.0,0.2,dot(normalize(view.world_position),to_sun));
            dark *= 1.0 - 0.95 * ground * day;
        }
    }
    // Preserve the blue studio fill used for terrain comparisons.
    var background = select(vec3(0.002,0.005,0.015),vec3(0.0008,0.0015,0.0035),natural());
    let eye = view.world_position * EARTH_RADIUS;
    if has_atmosphere != 0u {
        let altitude = smoothstep(4500.0,42000.0,length(eye)-EARTH_RADIUS);
        let night = 1.0 - smoothstep(-0.31,-0.04,dot(normalize(eye),sun));
        let clear = max(altitude,select(0.0,night,natural()));
        dark *= clear;
        background *= clear;
    }
    // Diffuse starlight fades sooner than individual bright stars.
    let space = background + wide * dark * (points + dark * galaxy);
    if has_atmosphere == 0u { return vec4(space,1.0); }
    let distance = length(eye) + 2.0 * EARTH_RADIUS;
    return vec4(atmosphere(eye,ray,distance,sun,space), 1.0);
}
