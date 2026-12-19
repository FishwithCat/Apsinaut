import package::shaders::facets::regional_paint;
import package::shaders::hillshade::{downhill, hillshade};
import package::shaders::atmosphere::{atmosphere, sunlight};
import bevy_pbr::render::{
    forward_io::{Vertex, VertexOutput, decompress_vertex},
    mesh_functions,
    mesh_view_bindings::view,
    view_transformations::position_world_to_clip,
};

@group(constants::MATERIAL_BIND_GROUP) @binding(0) var<uniform> planet: vec4<f32>;

// Toward the sun in east/up/south coordinates. No visible solar disk.
const SUN = vec3(0.67, 0.67, -0.33);

@vertex
fn vertex(input: Vertex) -> VertexOutput {
    let v = decompress_vertex(input, input.instance_index);
    let model = mesh_functions::get_world_from_local(input.instance_index);
    let p = (model * vec4(v.position, 1.0)).xyz;
    var out: VertexOutput;
    out.world_position = vec4(p, 1.0);
    out.position = position_world_to_clip(p);
    out.world_normal = mesh_functions::mesh_normal_local_to_world(v.normal, input.instance_index);
    out.color = v.color;
    out.uv_b = v.uv_b;
    out.uv = v.uv;
    return out;
}

fn stars(ray: vec3<f32>, scale: f32) -> f32 {
    let grid = ray * scale;
    let cell = fract(floor(grid) * vec3(0.1031,0.113,0.097));
    let seed = fract(dot(cell, cell.yzx + 21.0));
    let d = fract(grid)-0.5;
    return smoothstep(0.82,1.0,seed) * exp(-125.0*dot(d,d));
}

@fragment
fn fragment(in: VertexOutput) -> @location(0) vec4<f32> {
    let offset = in.world_position.xyz;
    let ray = normalize(offset);
    let eye = -planet.xyz;
    let sun = normalize(SUN);
    let altitude = planet.w;
    let space = smoothstep(4500.0, 42000.0, altitude);
    let orbit = smoothstep(50000.0, 260000.0, altitude);
    // Alpha encodes negative regional elevation (m), water (1) or sky (2).
    let kind = in.color.a;
    let facet = normalize(cross(dpdy(offset),dpdx(offset)));
    let pixel = mat2x2(dpdx(offset.xz),dpdy(offset.xz));
    let shore_width = max(0.001,fwidth(in.uv.x));
    let slope = downhill(offset, in.uv_b.x);
    if kind > 1.5 {
        let star = stars(ray,190.0)*0.76 + stars(ray,317.0)*0.42;
        let night = vec3(0.012,0.019,0.038) + star;
        return vec4(atmosphere(eye,ray,length(offset),sun,space*night),1.0);
    }
    // Remove per-triangle variation gradually as a face shrinks on screen.
    let footprint = in.uv.y / max(1.0,length(offset));
    let detail = smoothstep(0.003,0.021,footprint);
    let regional = smoothstep(3500.0,22000.0,altitude);
    let local = offset - planet.xyz;
    let radial = normalize(local);
    let range = length(offset);
    // Reference resolution keeps facet proportions stable across displays.
    // Use the sphere normal so fine slopes cannot perturb level selection.
    let incidence = max(0.055,abs(dot(ray,radial)));
    let px = 400.0 * view.clip_from_view[1][1] * pow(incidence,0.65) / range;
    let n = normalize(mix(radial,in.world_normal,detail));
    let shore = in.uv.x;
    let local_weight = (1.0-regional)*(1.0-smoothstep(6000.0,15000.0,length(local.xz)));
    let seed = fract(sqrt(in.uv.y)*1.137);
    let visible = smoothstep(5.0,36.0,px*in.uv.y);
    let sparkle = mix(1.0,visible,smoothstep(15.0,135.0,altitude));
    let variation = (seed-0.5)*detail*sparkle*(1.0-smoothstep(40.0,610.0,altitude));
    let direct = sunlight(local,sun);
    let diffuse = max(dot(sun,n),0.0);
    let light = vec3(0.29,0.38,0.50) + diffuse*direct*vec3(1.16,1.13,1.05);
    var color = in.color.rgb * light * (1.0+variation*0.23);
    if kind < 0.5 {
        let height = -kind;
        let broad = mix(vec3(0.223,0.454,0.13),vec3(0.024,0.205,0.104),saturate(height/90.0));
        color = mix(color,broad*light,regional*(1.0-smoothstep(12000.0,30000.0,length(local.xz))));
        let sand = mix(vec3(0.60,0.36,0.17),vec3(0.90,0.69,0.36),smoothstep(4.0,5.0,shore));
        let beach = mix(5.0,27.0,local_weight);
        color = mix(sand*light*(1.0+variation*0.30),color,smoothstep(beach*0.985,beach,shore));
        color *= 1.0 + clamp(dot(n-radial,sun)*2.7,-0.44,0.34);
        let coast = vec3(0.92,0.68,0.40);
        let foothill = mix(vec3(0.36,0.62,0.32),vec3(0.09,0.38,0.28),smoothstep(10.0,420.0,height));
        let rock = mix(vec3(0.76,0.29,0.18),vec3(0.98,0.78,0.59),smoothstep(790.0,1550.0,height));
        let albedo = mix(mix(coast,foothill,smoothstep(5.0,32.0,height)),rock,smoothstep(390.0,810.0,height));
        let key = normalize((view.world_from_view * vec4(-0.8,0.75,-0.4,0.0)).xyz);
        let facing = dot(normalize(mix(radial,facet,detail)),key);
        let shade = vec3(0.30,0.35,0.41) + vec3(1.15,1.07,0.95)*direct*max(facing,0.0);
        // Anchor the raking light to the landscape throughout the roll.
        let side = normalize(vec3(-0.45,0.0,0.89));
        let surface = albedo * shade;
        let relief = hillshade(surface, slope, side, in.uv_b.y);
        let strength = detail * smoothstep(15.0,160.0,height) * smoothstep(40000.0,120000.0,altitude);
        let land = mix(surface, relief, strength);
        color = mix(color,land,smoothstep(25000.0,145000.0,altitude));
    } else {
        let depth = smoothstep(0.0,1400.0,-shore);
        let lagoon = mix(vec3(0.068,0.63,0.55),vec3(0.011,0.20,0.37),depth);
        color = mix(color,lagoon*(1.0+variation*0.26),local_weight);
        let foam = 1.0-smoothstep(1.15,1.65+variation*0.5,abs(shore));
        color = mix(color,vec3(0.78,0.98,0.89),foam*local_weight);
        let glint = pow(max(0.0,dot(normalize(sun-ray),n)),60.0);
        color += glint * vec3(0.17,0.25,0.27);
        let low = 1.0-smoothstep(20.0,1600.0,altitude);
        let reflection = length(reflect(ray,n)-sun);
        let shimmer = smoothstep(-0.32,0.43,variation);
        color += low * vec3(1.0,0.75,0.44) * (0.14+shimmer) * exp(-reflection*4.0)*direct;
        let teal = vec3(0.016,0.168,0.17)+in.color.rgb*vec3(0.98,0.56,0.34);
        color = mix(color,teal,orbit);
    }
    let near = smoothstep(45.0,640.0,altitude) * smoothstep(350.0,3100.0,range);
    let far = smoothstep(52000.0,192000.0,altitude);
    let weight = near * (1.0-far) * (1.0-smoothstep(185000.0,330000.0,length(local.xz)));
    if weight > 0.0 {
        var coarse = regional_paint(local.xz,kind > 0.5,px,pixel);
        if kind < 0.5 {
            let rim = smoothstep(0.22,1.70,shore/shore_width);
            coarse = mix(vec3(0.96,0.69,0.35),coarse,rim);
        } else {
            let shallows = (1.0-smoothstep(0.0,1050.0,-shore))*local_weight;
            coarse = mix(coarse,vec3(0.067,0.66,0.54),0.64*shallows);
        }
        color = mix(color,coarse,weight);
    }
    return vec4(atmosphere(eye,ray,range,sun,color),1.0);
}
