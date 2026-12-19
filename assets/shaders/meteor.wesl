import bevy_pbr::render::{
    forward_io::{Vertex, VertexOutput, decompress_vertex},
    mesh_view_bindings::view,
};

// Camera-relative center and radius in Earth radii.
@group(constants::MATERIAL_BIND_GROUP) @binding(0) var<uniform> head: vec4<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(1) var<uniform> axis: vec4<f32>; // upstream, mesh (rock 0, marker 1, cap 2, wake 3)
@group(constants::MATERIAL_BIND_GROUP) @binding(2) var<uniform> surface: vec4<f32>; // RGB exitance, show rock
@group(constants::MATERIAL_BIND_GROUP) @binding(3) var<uniform> gas: vec4<f32>; // head RGB, marker
@group(constants::MATERIAL_BIND_GROUP) @binding(4) var<uniform> sun: vec4<f32>; // direct light, studio fill
@group(constants::MATERIAL_BIND_GROUP) @binding(5) var<uniform> shape: vec4<f32>; // gap and thickness in radii, gas gain, shock visibility

@vertex
fn vertex(input: Vertex) -> VertexOutput {
    let v = decompress_vertex(input, input.instance_index);
    var out: VertexOutput;
    var p = head.xyz + head.w * v.position;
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
    if axis.w == 2.0 {
        // Clip all sheets before rasterization when the cap is inactive.
        if gas.w > 0.0 || all(gas.rgb == vec3(0.0)) {
            out.position = vec4(0.0, 0.0, -1.0, 1.0);
            return out;
        }
        // Fix the facets to Earth and flow, even when looking along the axis.
        let reference = select(vec3(0.0,1.0,0.0), vec3(1.0,0.0,0.0), abs(nose.y) > 0.99);
        let right = normalize(cross(reference, nose));
        let up = cross(nose, right);
        let z = v.position.z + shape.x + shape.y * v.uv.x;
        p = head.xyz + head.w * (right*v.position.x + up*v.position.y + nose*z);
    } else if axis.w == 1.0 {
        if gas.w == 0.0 {
            out.position = vec4(0.0, 0.0, -1.0, 1.0);
            return out;
        }
        let back = -nose;
        let lateral = cross(back, normalize(head.xyz));
        var across = vec3(1.0,0.0,0.0);
        if length(lateral) > 1e-6 { across = normalize(lateral); }
        let uv = 2.0 * v.position.xy;
        p = head.xyz + head.w * (back*uv.x + across*uv.y);
        out.uv = uv;
    }
    out.position = view.clip_from_view * vec4((view.view_from_world * vec4(p,0.0)).xyz,1.0);
    out.world_position = vec4(p,1.0);
    @if(VERTEX_NORMALS)
    out.world_normal = v.normal;
    return out;
}

@fragment
fn fragment(in: VertexOutput) -> @location(0) vec4<f32> {
    if axis.w == 0.0 {
        if gas.w > 0.0 { discard; }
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
        let glow = mix(residual, heated, shape.w);
        return vec4(surface.w * (rock + surface.rgb * glow), 1.0);
    }

    if axis.w == 2.0 {
        // Flat normals are in the flow frame. Keep the ivory highlights
        // attached to the same planes when the camera moves.
        let n = in.world_normal;
        let light = saturate(0.5 + dot(n.xy, vec2(1.9,1.35)));
        let amber = mix(vec3(0.8,0.14,0.02), vec3(1.5,0.55,0.09), light);
        let ivory = mix(vec3(0.80,0.26,0.035), vec3(1.55,1.5,1.35), light);
        let crest = select(amber, ivory, in.uv.x > 0.5);
        let tint = select(crest, vec3(0.30,0.055,0.010), in.uv.x > 0.75);
        return vec4(gas.rgb * tint * in.uv.y, 0.0);
    }

    @if(VERTEX_COLORS) {
        let falloff = max(0.0, 1.0 - dot(in.uv, in.uv));
        return vec4(in.color.rgb * shape.z * falloff * falloff * falloff, 0.0);
    }

    // Terrain depth still occludes the lower arc of the crossing marker.
    let r = length(in.uv);
    let arc = 1.0-smoothstep(0.045,0.15,abs(r-1.55));
    let center = 1.0-smoothstep(0.14,0.23,r);
    return vec4(vec3(0.3,5.0,8.0)*(arc+center),0.0);
}
