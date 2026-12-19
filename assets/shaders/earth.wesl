import package::shaders::hillshade::{downhill, hillshade};
import package::shaders::atmosphere::{atmosphere, sunlight, globe_sun, EARTH_RADIUS};
import bevy_pbr::render::{
    forward_io::{Vertex, VertexOutput, decompress_vertex},
    mesh_view_bindings::view,
    view_transformations::position_world_to_clip,
};

@vertex
fn vertex(input: Vertex) -> VertexOutput {
    let v = decompress_vertex(input, input.instance_index);
    let p = v.position;
    var out: VertexOutput;
    out.position = position_world_to_clip(p);
    out.world_position = vec4(p, 1.0);
    out.world_normal = normalize(p);
    out.color = v.color;
    out.uv_b = v.uv_b;
    return out;
}

@fragment
fn fragment(in: VertexOutput) -> @location(0) vec4<f32> {
    let p = in.world_position.xyz;
    let eye = normalize(view.world_position - p);
    let normal = normalize(cross(dpdy(p), dpdx(p)));
    // Studio lighting follows the viewer, keeping every longitude inspectable.
    let sun = globe_sun(view.world_from_view);
    let diffuse = max(0.0, dot(normal, sun));
    let light = vec3(0.20, 0.26, 0.38) + diffuse * sunlight(p * EARTH_RADIUS, sun) * vec3(1.12, 1.10, 1.08);
    let glint = pow(max(dot(normal, normalize(eye + sun)), 0.0), 52.0);
    let slope = downhill(p * EARTH_RADIUS, in.uv_b.x);
    let strength = (1.0 - in.color.a) * smoothstep(10.0,140.0,in.uv_b.x)
                 * (1.0 - smoothstep(1.1,1.7,length(view.world_position)));
    let base = in.color.rgb * light;
    let relief = hillshade(base, slope, sun, in.uv_b.y);
    let surface = mix(base, relief, strength) + in.color.a * glint * vec3(0.06, 0.14, 0.17);
    let distance = length(view.world_position - p) * EARTH_RADIUS;
    return vec4(atmosphere(view.world_position * EARTH_RADIUS, -eye, distance, sun, surface), 1.0);
}
