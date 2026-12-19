import package::shaders::ocean::{beach_sand, edge_foam, ocean, surf};
import package::shaders::hillshade::hillshade;
import package::shaders::facets::regional_paint;
import package::shaders::atmosphere::{atmosphere, sunlight, globe_sun, launch_sun, natural, skylight, surface_light, EARTH_RADIUS};
import bevy_pbr::render::{
    forward_io::{Vertex, VertexOutput, decompress_vertex},
    mesh_view_bindings::view,
};

@group(constants::MATERIAL_BIND_GROUP) @binding(0) var<uniform> ocean_from_eye: mat4x4<f32>;

@vertex
fn vertex(input: Vertex) -> VertexOutput {
    let v = decompress_vertex(input, input.instance_index);
    let p = v.position;
    var out: VertexOutput;
    // Vertex positions are already camera-relative. Only rotate them.
    let local = (view.view_from_world * vec4(p, 0.0)).xyz;
    out.position = view.clip_from_view * vec4(local, 1.0);
    out.world_position = vec4(p, 1.0);
    out.world_normal = v.normal;
    out.uv = v.uv;
    out.color = v.color;
    out.uv_b = v.uv_b;
    return out;
}

@fragment
fn fragment(in: VertexOutput) -> @location(0) vec4<f32> {
    let offset = in.world_position.xyz;
    let p = offset + view.world_position;
    let eye = -normalize(offset);
    // At eye height a pixel spans millimeters. Taking the cross product
    // in Earth radii can underflow during normalization on mobile GPUs.
    let meters = offset * EARTH_RADIUS;
    let normal = normalize(cross(dpdy(meters), dpdx(meters)));
    let sun = globe_sun(view.world_from_view);
    let direct = sunlight(p * EARTH_RADIUS, sun);
    let sky = select(vec3(1.0), skylight(dot(normalize(p),sun)), natural());
    let specular = select(vec3(1.0), direct, natural());
    let light = surface_light(sky,direct,dot(normal,sun));
    let glint = pow(max(dot(normal, normalize(eye + sun)), 0.0), 52.0);
    let slope = in.world_normal;
    let exterior = in.uv.x > 9000000.0;
    let coverage = select(0.0, in.uv.y, exterior);
    let water = select(step(0.5, in.color.a), smoothstep(0.46, 0.60, in.color.a), exterior);
    let pigment = mix(in.color.rgb, vec3(0.020, 0.29, 0.44), water * coverage);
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
    surface = mix(surface, rock, coverage * (1.0 - water));
    let distance = length(offset) * EARTH_RADIUS;
    // The close-range inset uses the same nested shading and shore field
    // as the ascent. Its influence goes to zero well inside the shared rim.
    let footprint = mat2x2(dpdx(in.uv), dpdy(in.uv));
    let weight = (1.0 - smoothstep(160000.0,320000.0,length(in.uv)))
               * (1.0 - smoothstep(90000.0,490000.0,distance));
    let incidence = max(0.055,abs(dot(eye,normalize(p))));
    let px = 400.0 * view.clip_from_view[1][1] * pow(incidence,0.65) / max(1.0,distance);
    let shore = water - in.color.a;
    let shore_width = fwidth(in.color.a);
    let near = 1.0 - smoothstep(5000.0,15000.0,length(in.uv));
    if weight > 0.0 {
        var local = regional_paint(in.uv, water > 0.5, px, footprint,
            select(vec2(-0.45,0.89),launch_sun().xz,natural()));
        if water > 0.5 {
            let lagoon = mix(vec3(0.077,0.72,0.60), vec3(0.015,0.38,0.50),smoothstep(0.0,55.0,-shore));
            local = mix(local,lagoon,near*(1.0-smoothstep(0.0,850.0,-shore)));
        } else {
            let sand = beach_sand(in.uv,px);
            local = mix(local, sand, near*(1.0-smoothstep(24.0,27.0,shore)));
        }
        surface = mix(surface, local * light, weight);
    }
    if water > 0.0 && px > 0.24 {
        let point = (ocean_from_eye * vec4(meters,1.0)).xyz;
        let rotation = mat3x3(ocean_from_eye[0].xyz,ocean_from_eye[1].xyz,ocean_from_eye[2].xyz);
        surface = mix(surface, ocean(surface,point,rotation*normalize(p),rotation*(-eye),rotation*sun,px,sky,specular),water);
        if coverage > 0.9 && in.color.a < 1.0 {
            let foam = edge_foam(surface,point,in.color.a,shore_width,px,sky);
            surface = mix(surface,foam,smoothstep(0.9,1.0,coverage));
        }
    }
    if near > 0.0 {
        surface = mix(surface,surf(surface,in.uv,shore,shore_width,px,light,sky),near);
    }
    return vec4(atmosphere(view.world_position * EARTH_RADIUS, -eye, distance, sun, surface), 1.0);
}
