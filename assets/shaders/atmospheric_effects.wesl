import bevy_pbr::render::{
    forward_io::{Vertex, VertexOutput, decompress_vertex},
    mesh_view_bindings::view,
};

// Camera-relative position and radius in active planet radii.
@group(constants::MATERIAL_BIND_GROUP) @binding(0) var<uniform> head: vec4<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(1) var<uniform> axis: vec4<f32>; // upstream
@group(constants::MATERIAL_BIND_GROUP) @binding(2) var<uniform> light: vec4<f32>; // head RGB, wake gain
@group(constants::MATERIAL_BIND_GROUP) @binding(3) var<uniform> shape: vec4<f32>; // gap and thickness in radii

@vertex
fn vertex(input: Vertex) -> VertexOutput {
    let v = decompress_vertex(input, input.instance_index);
    var out: VertexOutput;

    out.uv = v.uv;
    @if(VERTEX_COLORS) {
        // Facets use their actual positions (zero UV). Distant deposits
        // carry a camera-facing offset in units of the radius in color.a.
        let center = (view.view_from_world * vec4(v.position,0.0)).xyz;
        out.position = view.clip_from_view * vec4(center + vec3(v.uv * v.color.a,0.0),1.0);
        out.color = v.color;
        return out;
    }
    let nose = axis.xyz;
    // Fix the facets to the planet and flow, even when looking along the axis.
    let reference = select(vec3(0.0,1.0,0.0), vec3(1.0,0.0,0.0), abs(nose.y) > 0.99);
    let right = normalize(cross(reference, nose));
    let up = cross(nose, right);
    let z = v.position.z + shape.x + shape.y * v.uv.x;
    let p = head.xyz + head.w * (right*v.position.x + up*v.position.y + nose*z);
    out.position = view.clip_from_view * vec4((view.view_from_world * vec4(p,0.0)).xyz,1.0);
    out.world_position = vec4(p,1.0);
    @if(VERTEX_NORMALS)
    out.world_normal = v.normal;
    return out;
}

@fragment
fn fragment(in: VertexOutput) -> @location(0) vec4<f32> {
    @if(VERTEX_COLORS) {
        let falloff = max(0.0, 1.0 - dot(in.uv, in.uv));
        return vec4(in.color.rgb * light.w * falloff * falloff * falloff, 0.0);
    }

    // Flat normals are in the flow frame. Keep the ivory highlights
    // attached to the same planes when the camera moves.
    let n = in.world_normal;
    let highlight = saturate(0.5 + dot(n.xy, vec2(1.9,1.35)));
    let amber = mix(vec3(0.8,0.14,0.02), vec3(1.5,0.55,0.09), highlight);
    let ivory = mix(vec3(0.80,0.26,0.035), vec3(1.55,1.5,1.35), highlight);
    let crest = select(amber, ivory, in.uv.x > 0.5);
    let tint = select(crest, vec3(0.30,0.055,0.010), in.uv.x > 0.75);
    return vec4(light.rgb * tint * in.uv.y, 0.0);
}
