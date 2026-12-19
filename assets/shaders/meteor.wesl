import bevy_pbr::render::{
    forward_io::{Vertex, VertexOutput, decompress_vertex},
    mesh_view_bindings::view,
};

// Camera-relative center and radius, then the displacement back along
// the trajectory. All lengths are in Earth radii until normalized below.
@group(constants::MATERIAL_BIND_GROUP) @binding(0) var<uniform> head: vec4<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(1) var<uniform> wake: vec4<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(2) var<uniform> heat: vec4<f32>;

@vertex
fn vertex(input: Vertex) -> VertexOutput {
    let v = decompress_vertex(input, input.instance_index);
    var out: VertexOutput;
    var p = head.xyz + head.w * v.position;
    out.uv = v.uv;
    if wake.w > 0.0 {
        let span = length(wake.xyz) / head.w;
        var back = vec3(0.0,0.0,1.0);
        if span > 0.0 { back = normalize(wake.xyz); }
        let across = normalize(cross(back,head.xyz));
        let uv = vec2(mix(-9.0,span+9.0,0.5+0.5*v.position.x),9.0*v.position.y);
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
    if wake.w == 0.0 {
        if heat.w > 0.0 { discard; }
        let n = normalize(in.world_normal);
        let diffuse = max(0.0,dot(n,normalize(vec3(-0.52,-0.48,0.71))));
        let stone = vec3(0.063,0.052,0.048) + diffuse * vec3(0.35,0.31,0.27);
        let leading = max(0.0,-dot(n,wake.xyz/max(length(wake.xyz),1e-10)));
        let hot = heat.x*heat.x;
        let ember = hot*vec3(0.88,0.075,0.009)*(0.5+diffuse);
        let fire = heat.y * vec3(2.6,1.35,0.72) * (0.27+leading);
        return vec4(stone + ember + fire,1.0);
    }

    let r = length(in.uv);
    // Switch to a hollow reference marker when the geometric sphere
    // would clip the water. Terrain depth still occludes the lower arc.
    if heat.w > 0.0 {
        let arc = 1.0-smoothstep(0.045,0.15,abs(r-1.55));
        let center = 1.0-smoothstep(0.14,0.23,r);
        return vec4(vec3(0.25,0.85,1.0)*(arc+center),0.0);
    }
    let x = in.uv.x;
    let span = length(wake.xyz)/head.w;
    let age = saturate(x/max(0.01,span));
    let wave = sin(2.3*x-heat.z*16.0) + sin(0.7*x-heat.z*10.0);
    let y = abs(in.uv.y + wave*0.16*age);
    let width = 1.05 + age*(1.8+0.26*wave);
    let plume = exp(-2.7*y*y/(width*width)) * smoothstep(0.0,1.0,x) * (1.0-age)*(1.0-age);
    let glow = exp(-r*0.63)*(1.0-smoothstep(6.0,9.0,r));
    let core = exp(-16.0*y*y/(width*width)) * plume;
    let color = vec3(1.0,0.21,0.033)*(1.7*glow+plume) + vec3(1.0,0.72,0.41)*core;
    return vec4(heat.y*color,0.0);
}
