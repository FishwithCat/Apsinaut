import bevy_pbr::render::{
    forward_io::{Vertex, VertexOutput, decompress_vertex},
    mesh_view_bindings::view,
};
import package::shaders::lighting::{natural, night_reference, observer, sky_data};
import package::shaders::atmosphere::{EARTH_RADIUS, sunlight};

@vertex
fn vertex(input: Vertex) -> VertexOutput {
    let v = decompress_vertex(input,input.instance_index);
    let inertial = mat3x3<f32>(sky_data.ix.xyz,sky_data.iy.xyz,sky_data.iz.xyz);
    let ray = transpose(inertial) * v.position;
    let direction = (view.view_from_world * vec4(ray,0.0)).xyz;
    let center = view.clip_from_view * vec4(direction,1.0);

    var out: VertexOutput;
    // Offset in physical pixels at reverse-Z infinity. Even the brightest
    // halo ends three pixels from its center, including at the frame edges.
    out.uv = v.uv * 3.0;
    let offset = out.uv * (2.0 * center.w) / view.viewport.zw;
    out.position = vec4(center.xy + offset,0.0,center.w);
    out.world_position = vec4(ray,0.0);
    out.color = v.color;
    return out;
}

@fragment
fn fragment(in: VertexOutput) -> @location(0) vec4<f32> {
    let r2 = dot(in.uv,in.uv);
    if r2 >= 9.0 { discard; }
    let peak = max(in.color.r,max(in.color.g,in.color.b));
    let halo = in.color.a;
    let sigma = 0.45 + 0.32 * peak + 0.15 * halo;
    let core = exp(-0.5 * r2 / (sigma * sigma));
    let glow = 0.07 * halo * exp(-0.35 * r2);
    var color = in.color.rgb * (core + glow) * select(0.12,night_reference(),natural());
    if sky_data.bodies[observer()].eye.w > 0.5 {
        color *= sunlight(view.world_position * EARTH_RADIUS,normalize(in.world_position.xyz));
    }
    return vec4(color,0.0);
}
