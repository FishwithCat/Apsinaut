import bevy_pbr::render::{
    forward_io::{Vertex, VertexOutput, decompress_vertex},
    mesh_view_bindings::view,
};
import package::shaders::lighting::{sky_data, basis, observer, natural};
import package::shaders::atmosphere::{sunlight, EARTH_RADIUS};

@group(constants::MATERIAL_BIND_GROUP) @binding(0) var<uniform> slot: u32;
@group(constants::MATERIAL_BIND_GROUP) @binding(1) var<uniform> style: vec4<f32>;

// Additive emission at the star's depth. A foreground mesh, including
// the opaque photosphere, covers the corresponding part of this plane.
@vertex
fn vertex(input: Vertex) -> VertexOutput {
    let v = decompress_vertex(input,input.instance_index);
    let star = sky_data.bodies[slot];
    let line = normalize(star.eye.xyz);
    let pole = select(vec3(0.0,1.0,0.0),vec3(1.0,0.0,0.0),abs(line.y)>0.98);
    let right = normalize(cross(line,pole));
    let up = cross(right,line);
    let local = star.eye.xyz + (right*v.position.x+up*v.position.y)*star.center.w*3.5;
    var out: VertexOutput;
    out.position = view.clip_from_view * vec4((view.view_from_world*vec4(local,0.0)).xyz,1.0);
    out.world_position = vec4(local,1.0);
    return out;
}

@fragment
fn fragment(in: VertexOutput) -> @location(0) vec4<f32> {
    if !natural() && observer() != slot { discard; }
    let star = sky_data.bodies[slot];
    let ray = normalize(in.world_position.xyz);
    let line = normalize(star.eye.xyz);
    let offset = ray - dot(ray,line)*line;
    let radius = length(offset)*length(star.eye.xyz)/star.center.w;
    let h = max(0.0,radius-1.0);
    let n = transpose(basis(slot)) * (offset/max(1e-8,length(offset)));
    let t = sky_data.info.z;
    // Quantized, co-rotating streamers and a narrow red chromosphere.
    let wave = sin(13.0*n.x+9.0*n.y+2.0*sin(n.z*7.0+t)) * cos(n.z*14.0-5.0*n.x-t);
    let plume = sin(dot(n,vec3(17.0,-23.0,31.0)) + wave*3.0 + t);
    let threads = sin(dot(n,vec3(85.0,101.0,75.0)) + wave*4.0 + t*2.0 + h*plume*3.0);
    let strands = floor(7.0*(0.5+0.5*threads))/7.0;
    let falloff = exp(-h*(7.6+2.8*wave+1.4*plume));
    let intensity = (0.16+0.20*strands)*falloff + 0.04*exp(-h*1.9);
    var color = style.rgb * vec3(1.0,0.43,0.18)*intensity;
    color += vec3(1.5,0.16,0.012)*exp(-h*54.0)*(0.65+0.5*strands);
    // Illustrative inner streamers in photospheric units. The extended
    // faint component remains visible when the disk is occulted.
    if natural() {
        color += style.rgb * vec3(1.0,0.43,0.18) * intensity
            * (0.36 * sky_data.iy.w * exp(-h*14.0));
    }
    if sky_data.bodies[observer()].eye.w > 0.5 {
        color *= sunlight(view.world_position*EARTH_RADIUS,ray);
    }
    // Premultiplied additive blending requires zero source alpha to keep
    // the underlying star field, including the corners of the billboard.
    let plane_radius = length(in.world_position.xyz-star.eye.xyz)/star.center.w;
    return vec4(color*(1.0-smoothstep(2.0,3.4,plane_radius)),0.0);
}
