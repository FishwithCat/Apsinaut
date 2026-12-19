import bevy_pbr::render::{
    forward_io::{Vertex, VertexOutput, decompress_vertex},
    mesh_view_bindings::view,
    view_transformations::position_world_to_clip,
};

@vertex
fn vertex(input: Vertex) -> VertexOutput {
    let v = decompress_vertex(input, input.instance_index);
    // Mesh positions are Earth-centered in radii. Restore true height below 0.1 radii.
    let exaggeration = 1.0 + 19.0 * smoothstep(1.1, 2.4, length(view.world_position));
    let radial = normalize(v.position);
    let p = radial * (1.0 + (length(v.position) - 1.0) * exaggeration);
    var out: VertexOutput;
    out.position = position_world_to_clip(p);
    out.world_position = vec4(p, 1.0);
    out.world_normal = radial;
    out.color = v.color;
    return out;
}

@fragment
fn fragment(in: VertexOutput) -> @location(0) vec4<f32> {
    let p = in.world_position.xyz;
    let radial = normalize(p);
    let eye = normalize(view.world_position - p);
    let normal = normalize(cross(dpdy(p), dpdx(p)));
    // Studio lighting follows the viewer, keeping every longitude inspectable.
    let sun = normalize((view.world_from_view * vec4(-0.78, 0.52, 1.0, 0.0)).xyz);
    let diffuse = max(0.0, dot(normal, sun));
    let light = vec3(0.20, 0.26, 0.38) + diffuse * vec3(0.98, 0.92, 0.83);
    let glint = pow(max(dot(normal, normalize(eye + sun)), 0.0), 52.0);
    let surface = in.color.rgb * light + in.color.a * glint * vec3(0.06, 0.14, 0.17);
    let rim = pow(1.0 - saturate(dot(radial, eye)), 3.0);
    return vec4(surface + rim * vec3(0.18, 0.51, 0.86), 1.0);
}
