import bevy_pbr::render::{
    forward_io::{Vertex, VertexOutput, decompress_vertex},
    mesh_view_bindings::view,
};
import package::shaders::lighting::{sky_data, basis, observer, natural, globe_sun};
import package::shaders::atmosphere::{atmosphere, EARTH_RADIUS};

@group(constants::MATERIAL_BIND_GROUP) @binding(0) var<uniform> slot: u32;
@group(constants::MATERIAL_BIND_GROUP) @binding(1) var<uniform> style: vec4<f32>;

@vertex
fn vertex(input: Vertex) -> VertexOutput {
    let v = decompress_vertex(input,input.instance_index);
    let star = sky_data.bodies[slot];
    let local = star.eye.xyz + (basis(slot) * v.position) * star.center.w;
    var out: VertexOutput;
    out.position = view.clip_from_view * vec4((view.view_from_world * vec4(local,0.0)).xyz,1.0);
    out.world_position = vec4(local,1.0);
    out.world_normal = v.normal;
    out.uv = v.uv;
    return out;
}

fn random(n: vec3<f32>) -> f32 {
    var p = fract(n * vec3(31.12,37.89,39.31));
    p += dot(p,p.yzx+23.7);
    return fract((p.x+p.y)*p.z);
}

// The flat normal is a stable, seam-free cell identifier in local axes.
fn granules(n: vec3<f32>, mask: f32, mu: f32, clock: vec2<f32>) -> vec3<f32> {
    let seed = random(n);
    let flow = sin(dot(n,vec3(11.0,5.0,13.0)) + clock.y*3.0)
             + cos(n.y*18.0 + 2.5*sin(n.x*8.0+clock.y*2.0) + n.z*6.0);
    let field = sin(n.z*33.0 + 1.5*flow + clock.x) * cos(n.x*26.0 - n.y*14.0 + flow);
    let pulse = sin(seed*24.0 + clock.x*4.0 + 2.0*flow);
    let heat = saturate(0.48+0.13*flow+0.19*field+(seed-0.5)*0.44+style.w*0.13*pulse);
    let glow = mix(vec3(1.1,0.46,0.045),vec3(1.45,1.22,1.13),heat);
    let faculae = smoothstep(0.68,0.91,heat);
    let photosphere = style.rgb * glow + vec3(0.34,0.27,0.28)*faculae;
    let limb = mix(vec3(0.86,0.74,0.27),vec3(1.0),sqrt(mu));
    let spot = mask + 0.07 * sin(clock.y*4.0 + n.y*30.0) + (seed-0.5)*0.17;
    let umbra = mix(vec3(0.074,0.011,0.004), vec3(0.48,0.096,0.014), smoothstep(0.28,0.7,spot));
    let strength = saturate((1.0-smoothstep(0.67,0.99,spot))*style.w);
    return mix(photosphere,umbra,strength)*limb;
}

@fragment
fn fragment(in: VertexOutput) -> @location(0) vec4<f32> {
    if !natural() && observer() != slot { discard; }
    let star = sky_data.bodies[slot];
    let ray = normalize(in.world_position.xyz);
    let n = normalize(in.world_normal);
    let mu = saturate(-dot(basis(slot)*n,ray));
    let clock = sky_data.info.zw;
    let size = star.center.w / length(star.eye.xyz) * view.clip_from_view[1][1];
    let resolved = smoothstep(0.025,0.13,size);
    // Keep daylight exposure in the wide lens, resolving individual
    // cells and dark spot groups as the disk grows in the frame.
    let disk = granules(n,in.uv.x,mu,clock);
    var color = mix(style.rgb * vec3(16.0,19.9,41.1),disk,resolved);
    if sky_data.bodies[observer()].eye.w > 0.5 {
        color = atmosphere(view.world_position * EARTH_RADIUS,ray,
            length(in.world_position.xyz)*EARTH_RADIUS,globe_sun(view.world_from_view),color);
    }
    return vec4(color,1.0);
}
