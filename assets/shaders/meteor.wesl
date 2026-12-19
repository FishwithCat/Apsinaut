import bevy_pbr::render::{
    forward_io::{Vertex, VertexOutput, decompress_vertex},
    mesh_view_bindings::view,
};

// Camera-relative center and radius in Earth radii.
@group(constants::MATERIAL_BIND_GROUP) @binding(0) var<uniform> head: vec4<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(1) var<uniform> axis: vec4<f32>; // upstream, mesh (rock 0, wake 1, cap 2)
@group(constants::MATERIAL_BIND_GROUP) @binding(2) var<uniform> surface: vec4<f32>; // RGB exitance, show rock
@group(constants::MATERIAL_BIND_GROUP) @binding(3) var<uniform> gas: vec4<f32>; // head RGB, marker
@group(constants::MATERIAL_BIND_GROUP) @binding(4) var<uniform> plume: vec4<f32>; // wake RGB, seconds
@group(constants::MATERIAL_BIND_GROUP) @binding(5) var<uniform> sun: vec4<f32>; // direct light, studio fill
@group(constants::MATERIAL_BIND_GROUP) @binding(6) var<uniform> shape: vec4<f32>; // gap, thickness, wake span in rock radii

@vertex
fn vertex(input: Vertex) -> VertexOutput {
    let v = decompress_vertex(input, input.instance_index);
    var out: VertexOutput;
    var p = head.xyz + head.w * v.position;
    out.uv = v.uv;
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
        let back = -nose;
        let lateral = cross(back, normalize(head.xyz));
        var across = vec3(1.0,0.0,0.0);
        if length(lateral) > 1e-6 { across = normalize(lateral); }
        let uv = vec2(mix(-9.0,shape.z+9.0,0.5+0.5*v.position.x),9.0*v.position.y);
        p = head.xyz + head.w * (back*uv.x + across*uv.y);
        out.uv = uv;
    }
    out.position = view.clip_from_view * vec4((view.view_from_world * vec4(p,0.0)).xyz,1.0);
    out.world_position = vec4(p,1.0);
    out.world_normal = v.normal;
    return out;
}

@fragment
fn fragment(in: VertexOutput) -> @location(0) vec4<f32> {
    if axis.w == 0.0 {
        if gas.w > 0.0 { discard; }
        // Retain opaque depth even in the isolated gas and wake passes.
        let diffuse = max(0.0, dot(normalize(in.world_normal), sun.xyz));
        let reflected = sun.w * vec3(0.063,0.052,0.048) + diffuse * vec3(0.35,0.31,0.27);
        return vec4(surface.w * (reflected + surface.rgb), 1.0);
    }

    if axis.w == 2.0 {
        return vec4(gas.rgb * in.uv.y, 0.0);
    }

    let r = length(in.uv);
    // Switch to a hollow reference marker when the geometric sphere
    // would clip the water. Terrain depth still occludes the lower arc.
    if gas.w > 0.0 {
        let arc = 1.0-smoothstep(0.045,0.15,abs(r-1.55));
        let center = 1.0-smoothstep(0.14,0.23,r);
        return vec4(vec3(0.3,5.0,8.0)*(arc+center),0.0);
    }
    let x = in.uv.x;
    let age = saturate(x/max(0.01,shape.z));
    let wave = sin(2.3*x-plume.w*16.0) + sin(0.7*x-plume.w*10.0);
    let y = abs(in.uv.y + wave*0.16*age);
    let width = 1.05 + age*(1.8+0.26*wave);
    let ribbon = exp(-2.7*y*y/(width*width)) * smoothstep(0.0,1.0,x) * (1.0-age)*(1.0-age);
    let core = exp(-16.0*y*y/(width*width));
    return vec4(plume.rgb * ribbon * (0.4 + 0.6 * core), 0.0);
}
