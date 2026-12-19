import bevy_pbr::render::{
    forward_io::{Vertex, VertexOutput, decompress_vertex},
    mesh_view_bindings::view,
};

@group(constants::MATERIAL_BIND_GROUP) @binding(0) var<uniform> terrain: vec4<f32>;

@vertex
fn vertex(input: Vertex) -> VertexOutput {
    let v = decompress_vertex(input, input.instance_index);
    let p = v.position + terrain.xyz;
    var out: VertexOutput;
    // The shared origin is subtracted in f64 on the CPU.
    let local = (view.view_from_world * vec4(p, 0.0)).xyz;
    out.position = view.clip_from_view * vec4(local, 1.0);
    out.world_position = vec4(p, 1.0);
    out.world_normal = v.normal;
    out.uv = v.uv;
    out.color = v.color;
    out.uv_b = v.uv_b;
    return out;
}
