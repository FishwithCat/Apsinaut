import bevy_pbr::render::{
    forward_io::{Vertex, VertexOutput, decompress_vertex},
    mesh_view_bindings::view,
};
import package::shaders::lighting::{sky_data, visibility, globe_sun, basis, observer, source};
import package::shaders::atmosphere::{atmosphere, EARTH_RADIUS};

@group(constants::MATERIAL_BIND_GROUP) @binding(0) var<uniform> slot: u32;

@vertex
fn vertex(input: Vertex) -> VertexOutput {
    let v = decompress_vertex(input, input.instance_index);
    let radial = basis(slot) * v.position;
    let body = sky_data.bodies[slot];
    // Rotate the center and mesh separately. Adding the two first rounds
    // away small facets when looking back at a moon from stellar distances.
    let offset = radial * body.center.w;
    let center = (view.view_from_world * vec4(body.eye.xyz,0.0)).xyz;
    let detail = (view.view_from_world * vec4(offset,0.0)).xyz;
    var out: VertexOutput;
    out.position = view.clip_from_view * vec4(center + detail,1.0);
    out.world_position = vec4(body.eye.xyz + offset,1.0);
    out.world_normal = radial;
    out.color = v.color;
    return out;
}

@fragment
fn fragment(in: VertexOutput) -> @location(0) vec4<f32> {
    let c = sky_data.bodies[slot].center;
    let p = c.xyz + in.world_normal * c.w;
    let normal = normalize(in.world_normal);
    let ray = normalize(in.world_position.xyz);
    let sun = normalize(source().xyz - p);
    let day = max(0.0, dot(normal,sun));
    let exposure = visibility(p,slot);
    // The night side stays opaque, even when it transits the Sun.
    // A bright crescent can cover only a fraction of a wide-angle pixel.
    // Reduce exposure in narrow captures without changing the silhouette.
    let wide = 1.0 - smoothstep(3.0,9.0,view.clip_from_view[1][1]);
    let fill = vec3(0.019,0.025,0.038) * (1.0 + 3.0 * wide);
    let pigment = in.color.rgb;
    var color = pigment * (fill + vec3(1.85,1.82,1.79) * day * exposure * (1.0 + 5.0 * wide));
    if sky_data.bodies[slot].eye.w > 0.5 {
        // Blue scattering on bodies with an atmosphere.
        let rim = pow(saturate(1.0 + dot(normal,ray)), 3.0);
        color += vec3(0.07,0.29,0.67) * (0.10 + rim) * sqrt(day) * exposure;
    }
    if sky_data.bodies[observer()].eye.w > 0.5 {
        // Scattering and extinction are shared with the adjacent sky.
        let key = globe_sun(view.world_from_view);
        color = atmosphere(view.world_position * EARTH_RADIUS,ray,
            length(in.world_position.xyz) * EARTH_RADIUS,key,color);
    }
    return vec4(color,1.0);
}
