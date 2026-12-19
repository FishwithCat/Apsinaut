import package::shaders::ocean::{edge_foam, ocean};
import package::shaders::hillshade::hillshade;
import package::shaders::atmosphere::{atmosphere, sunlight, globe_sun, natural, skylight, surface_light, EARTH_RADIUS};
import bevy_pbr::render::{
    forward_io::{Vertex, VertexOutput, decompress_vertex},
    mesh_view_bindings::view,
};

struct Origins {
    // Terrain origin relative to eye in radii and eye modulo 4096 m.
    terrain: vec4<f32>,
    ocean: vec4<f32>,
}
@group(constants::MATERIAL_BIND_GROUP) @binding(0) var<uniform> origins: Origins;

@vertex
fn vertex(input: Vertex) -> VertexOutput {
    let v = decompress_vertex(input, input.instance_index);
    let p = v.position + origins.terrain.xyz;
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

fn facet(p: vec2<f32>) -> f32 {
    let q = p / 8.0;
    let cell = floor(q);
    let side = step(1.0, dot(fract(q),vec2(1.0)));
    let seed = fract((dot(cell,vec2(123.0,379.0))+side*171.0)/512.0);
    return fract(seed*(seed+7.1)*13.0) - 0.5;
}

@fragment
fn fragment(in: VertexOutput) -> @location(0) vec4<f32> {
    let offset = in.world_position.xyz;
    let eye = -normalize(offset);
    let water = smoothstep(0.46, 0.60, in.color.a);
    // Coarse ocean triangles dip below sea level. Trace back toward the
    // eye to the unit sphere so excess haze cannot outline the facets.
    // Fade back to the mesh over the terrain relief transition.
    let altitude = (length(view.world_position) - 1.0) * EARTH_RADIUS;
    let sea = water * smoothstep(20000.0, 120000.0, altitude);
    let mesh = offset + view.world_position;
    let along = dot(mesh, eye);
    let depth = max(0.0, 1.0 - dot(mesh, mesh));
    let lift = sea * (sqrt(along * along + depth) - along);
    let p = mesh + eye * lift;
    let up = normalize(p);
    let distance = (length(offset) - lift) * EARTH_RADIUS;
    // At eye height a pixel spans millimeters. Taking the cross product
    // in Earth radii can underflow during normalization on mobile GPUs.
    let meters = offset * EARTH_RADIUS;
    let facet_normal = normalize(cross(dpdy(meters), dpdx(meters)));
    let normal = normalize(mix(facet_normal, up, sea));
    let sun = globe_sun(view.world_from_view);
    let direct = sunlight(p * EARTH_RADIUS, sun);
    let sky = select(vec3(1.0), skylight(dot(up,sun)), natural());
    let specular = select(vec3(1.0), direct, natural());
    let light = surface_light(sky,direct,dot(normal,sun));
    let glint = pow(max(dot(normal, normalize(eye + sun)), 0.0), 52.0);
    let slope = in.world_normal;
    let coverage = in.uv.y;
    // The DEM water fraction is an interpolated proxy for the shore.
    // Fade the illustrative sand band with interpolated elevation.
    let shelf = smoothstep(0.04,0.12,in.color.a) * (1.0-smoothstep(0.55,0.66,in.color.a));
    let beach = shelf * (1.0-smoothstep(4.0,9.0,in.uv_b.x));
    let beach_weight = coverage * (1.0-smoothstep(900.0,6000.0,length(meters)));
    let point = meters + origins.ocean.xyz;
    var sand = vec3(0.98,0.72,0.34);
    if beach*beach_weight > 0.0 {
        // Periodic 8 m triangles. Blend the three projections at oblique latitudes.
        let grain = vec3(facet(point.yz),facet(point.zx),facet(point.xy));
        sand *= 1.0 + 0.28*dot(up*up,grain)*(1.0-smoothstep(120.0,650.0,length(meters)));
    }
    let ground = mix(in.color.rgb,sand,beach*beach_weight);
    let pigment = mix(ground, vec3(0.015, 0.29, 0.42), water * coverage);
    let strength = (1.0 - water) * smoothstep(10.0,140.0,in.uv_b.x)
                 * (1.0 - smoothstep(1.1,1.7,length(view.world_position)));
    let base = pigment * light;
    let relief = hillshade(base, slope, sun, in.uv_b.y);
    var surface = mix(base, relief, strength) + water * glint * specular * vec3(0.06, 0.14, 0.17);
    // A steep face already has strong directional light. Roll off the
    // orbital contrast boost as real relief fills the field of view.
    let facing = dot(slope, sun);
    let grade = facing * inverseSqrt(facing * facing + 0.16 * 0.16);
    let rock = pigment * (sky * vec3(0.22, 0.29, 0.41) + 0.58 * light + sky * grade * vec3(0.29, 0.24, 0.16));
    surface = mix(surface, rock, coverage * (1.0 - water) * (1.0-beach*beach_weight));
    let incidence = max(0.055,abs(dot(eye,up)));
    let px = 400.0 * view.clip_from_view[1][1] * pow(incidence,0.65) / max(1.0,distance);
    let shore_width = fwidth(in.color.a);
    if water > 0.0 && px > 0.24 {
        surface = mix(surface, ocean(surface,point,up,-eye,sun,px,sky,specular),water);
        if coverage > 0.9 && in.color.a < 1.0 {
            let foam = edge_foam(surface,point,in.color.a,shore_width,px,sky);
            surface = mix(surface,foam,smoothstep(0.9,1.0,coverage));
        }
    }
    return vec4(atmosphere(view.world_position * EARTH_RADIUS, -eye, distance, sun, surface), 1.0);
}
