import bevy_pbr::render::{
    forward_io::{Vertex, VertexOutput, decompress_vertex},
    mesh_view_bindings::view,
};

// Camera-relative center and radius in Earth radii.
@group(constants::MATERIAL_BIND_GROUP) @binding(0) var<uniform> head: vec4<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(1) var<uniform> axis: vec4<f32>; // upstream, shock visibility
@group(constants::MATERIAL_BIND_GROUP) @binding(2) var<uniform> surface: vec4<f32>; // RGB exitance, show rock
@group(constants::MATERIAL_BIND_GROUP) @binding(3) var<uniform> sun: vec4<f32>; // direct light, studio fill

@vertex
fn vertex(input: Vertex) -> VertexOutput {
    let v = decompress_vertex(input, input.instance_index);
    var out: VertexOutput;
    @if(VERTEX_COLORS) {
        // Splash triangles are already relative to the camera.
        out.position = view.clip_from_view * vec4((view.view_from_world * vec4(v.position,0.0)).xyz,1.0);
        out.color = v.color;
        return out;
    }
    let p = head.xyz + head.w * v.position;
    @if(VERTEX_UVS_A)
    out.uv = v.uv;
    out.position = view.clip_from_view * vec4((view.view_from_world * vec4(p,0.0)).xyz,1.0);
    out.world_position = vec4(p,1.0);
    @if(VERTEX_NORMALS)
    out.world_normal = v.normal;
    return out;
}

@fragment
fn fragment(in: VertexOutput) -> @location(0) vec4<f32> {
    @if(VERTEX_COLORS) {
        let illumination = max(sun.w, length(sun.xyz));
        return vec4(in.color.rgb * mix(vec3(0.002,0.004,0.009),vec3(1.0),illumination),1.0);
    }
    @if(VERTEX_NORMALS) {
        // Retain opaque depth even in the isolated gas and wake passes.
        let n = normalize(in.world_normal);
        let diffuse = max(0.0, dot(n, sun.xyz));
        let reflected = sun.w * vec3(0.063,0.052,0.048) + diffuse * vec3(0.35,0.31,0.27);
        let mineral = in.uv.x;
        let rock = reflected * vec3(0.46,0.32,0.29) * (0.56 + 0.88 * mineral);
        // Directional color grading only. Surface exitance still controls cooling.
        let windward = saturate(0.42 + 0.58 * dot(n, axis.xyz) + 0.23 * mineral);
        let hot = windward * windward;
        let heated = vec3(0.11,0.018,0.009) + vec3(2.7,0.91,0.28) * hot;
        let residual = vec3(0.85,0.58,0.40) * (0.8 + 0.4 * mineral);
        let glow = mix(residual, heated, axis.w);
        return vec4(surface.w * (rock + surface.rgb * glow), 1.0);
    }
}
