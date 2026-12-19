// Nested triangles in the launch frame, in east/south meters.
// split.xyz is the line equation, scaled so length(split.xy) is the
// characteristic width in meters. split.w is the first child or zero.
// terrain stores mean land elevation (m), east/south grade and depth (m).
struct Facet {
    split: vec4<f32>,
    terrain: vec4<f32>,
}

@group(constants::MATERIAL_BIND_GROUP) @binding(1) var<storage, read> facets: array<Facet>;

fn paint(terrain: vec4<f32>, water: bool, tint: f32, side: vec2<f32>) -> vec3<f32> {
    if water {
        let shelf = mix(vec3(0.021,0.53,0.45), vec3(0.003,0.1,0.206),
                        smoothstep(0.0,42.0,terrain.w));
        return mix(shelf,vec3(0.004,0.042,0.13),smoothstep(40.0,260.0,terrain.w))
            * (1.0 + 0.18*tint);
    }
    let height = terrain.x;
    let plain = mix(vec3(0.247,0.467,0.13),vec3(0.016,0.14,0.082),smoothstep(0.0,55.0,height));
    let base = mix(plain,vec3(0.68,0.3,0.128),smoothstep(50.0,200.0,height));
    // Side light in the launch frame. Lowlands retain only a hint
    // of relief, so a few meters of elevation noise cannot dominate them.
    let facing = -dot(terrain.yz,side);
    let grade = facing * inverseSqrt(facing*facing + 0.006*0.006);
    let strength = mix(0.19,0.76,smoothstep(16.0,110.0,height));
    let lit = mix(base,vec3(1.0,0.66,0.30),max(grade,0.0)*strength);
    let shaded = mix(lit,vec3(0.012,0.045,0.09),max(-grade,0.0)*strength);
    return shaded * (1.0+0.10*tint);
}

// Each node keeps part of the light and passes the balance to a child.
// At a split, integrate both sides over one pixel to reduce shimmer. Only
// the first split crossing a pixel needs a second traversal in most cases.
fn regional_paint(p: vec2<f32>, water: bool, pixels_per_meter: f32,
                  footprint: mat2x2<f32>, side: vec2<f32>) -> vec3<f32> {
    var index = 0u;
    var remaining = 1.0;
    var neighbor = 0u;
    var coverage = 0.0;
    var result = vec3(0.0);
    for (var pass_id = 0; pass_id < 2; pass_id++) {
        for (var level = 0; level < 36; level++) {
            let node = facets[index];
            let width = length(node.split.xy) * pixels_per_meter;
            let first = u32(node.split.w);
            let rugged = smoothstep(24.0,120.0,node.terrain.x);
            let desired = select(mix(37.0,16.0,rugged),53.0,water);
            let finer = select(0.0,smoothstep(0.84,2.63,width/desired),first != 0u);
            if finer < 1.0 {
                let tint = fract(f32(index)*0.618034)-0.5;
                result += remaining*(1.0-finer)*paint(node.terrain,water,tint,side);
            }
            if finer == 0.0 { break; }
            remaining *= finer;
            let side = dot(node.split.xyz,vec3(p,1.0));
            let child = select(1u,0u,side >= 0.0);
            if neighbor == 0u {
                let span = max(0.001,length(node.split.xy * footprint));
                if abs(side) < 0.5*span {
                    neighbor = first + 1u - child;
                    coverage = remaining * (0.5 - abs(side)/span);
                    remaining -= coverage;
                }
            }
            index = first + child;
        }
        if neighbor == 0u { break; }
        index = neighbor;
        remaining = coverage;
    }
    return result;
}
