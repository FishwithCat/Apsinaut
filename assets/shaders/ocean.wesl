import bevy_pbr::render::mesh_view_bindings::globals;

const TAU = 6.28318530718;

// A staggered triangular lattice, independent of terrain tessellation.
// Evaluate two crossing waves at the three corners and take their plane's
// slope. Adjacent triangles share heights but keep distinct reflections.
// Periods divide Bevy's 3600 s clock and the 4096 m floating origin.
fn swell(p: vec2<f32>, cycles: f32) -> vec2<f32> {
    let grid = vec2(p.x - 0.5*p.y, p.y);
    let upper = dot(fract(grid), vec2(1.0)) > 1.0;
    let sign = select(1.0, -1.0, upper);
    let corner = floor(grid) + select(0.0, 1.0, upper);
    let x = corner.x + vec3(0.0, sign, 0.0);
    let y = corner.y + vec3(0.0, 0.0, sign);
    let phase = globals.time * cycles;
    // A small phase offset per vertex breaks up parallel rows offshore.
    let seed = fract((x*43.0 + y*113.0)/256.0);
    let jitter = 0.16 * (fract(seed*(seed+11.3)*31.0)-0.5);
    let h = sin(TAU * fract((x*13.0 + y*37.0)/256.0 + phase + jitter))
          + 0.62 * sin(TAU * fract((x*49.0 - y*17.0)/256.0 - phase*1.5 - jitter));
    let d = (h.yz - h.xx) * sign;
    return vec2(d.x, d.y - 0.5*d.x);
}

// Spacing in meters. Drop small facets before they turn into subpixel noise.
fn slopes(p: vec2<f32>, px: f32) -> vec2<f32> {
    var slope = 0.071 * swell(p/8.0, 0.125);
    if px > 0.8 {
        slope += 0.105 * smoothstep(0.8, 6.0, px) * swell(p.yx/2.0, 0.25).yx;
    }
    if px > 10.0 {
        slope += 0.035 * smoothstep(10.0, 40.0, px) * swell(p*2.0, 0.5);
    }
    return slope;
}

// Earth-fixed meters and directions. Blend projections around the sphere
// to avoid a longitude seam or a singularity at the poles.
fn ocean(base: vec3<f32>, p: vec3<f32>, up: vec3<f32>, ray: vec3<f32>,
         sun: vec3<f32>, px: f32, skylight: vec3<f32>, direct: vec3<f32>) -> vec3<f32> {
    let weight = smoothstep(0.35, 1.65, px);
    if weight == 0.0 { return base; }
    let axes = smoothstep(vec3(0.4), vec3(0.85), abs(up));
    var slope = vec3(0.0);
    if axes.y > 0.0 { slope += axes.y * vec3(slopes(p.xz,px),0.0).xzy; }
    if axes.x > 0.0 { slope += axes.x * vec3(0.0,slopes(p.yz,px)); }
    if axes.z > 0.0 { slope += axes.z * vec3(slopes(p.xy,px),0.0); }
    slope /= length(axes);
    let n = normalize(up - slope);
    let reflected = reflect(ray,n);
    let grazing = pow(1.0 - saturate(dot(-ray,n)), 4.0);
    let blue = mix(vec3(0.51,0.81,0.93), vec3(0.12,0.41,0.77),
                  smoothstep(0.0,0.7,dot(reflected,up)));
    // Approximate the warm band near the sun without a second sky march.
    let horizon = 1.0-smoothstep(0.0,0.38,dot(reflected,up));
    let warm = horizon * smoothstep(0.45,1.0,dot(reflected,sun)) * (1.0-skylight.r);
    let sky = mix(blue*skylight,vec3(0.95,0.31,0.055)*skylight.r,warm);
    let facing = clamp(dot(n-up,sun)*2.45, -0.42, 0.36);
    let water = mix(base * (1.0 + facing), sky, 0.04 + 0.34*grazing);
    let sunward = saturate(dot(reflected,sun));
    let glint = 0.13 * pow(sunward,16.0) + 0.62 * pow(sunward,190.0);
    return mix(base, water + glint * direct * vec3(1.0,0.94,0.75), weight);
}

// Keep the wash inside the mixed strip. Integer spatial frequencies keep
// the broken crests continuous at each 4096 m origin wrap.
fn edge_foam(base: vec3<f32>, p: vec3<f32>, mask: f32, width: f32, px: f32, sky: vec3<f32>) -> vec3<f32> {
    let nearby = smoothstep(0.24,1.2,px);
    let phase = TAU * (globals.time/6.0 + 0.13*sin(TAU*dot(p,vec3(19.0,31.0,57.0))/4096.0));
    let ripple = sin(TAU*dot(p,vec3(313.0,-215.0,158.0))/4096.0 - 2.0*phase);
    let edge = mask - 0.56 + 0.024*cos(phase) + 0.009*ripple;
    let lace = sin(TAU*dot(p,vec3(1073.0,757.0,-911.0))/4096.0 + phase);
    let aa = max(0.002,0.6*width);
    let lip = 1.0 - smoothstep(0.009-aa,0.009+aa,abs(edge+0.003*lace));
    let crest = abs(fract(4.0*edge-phase/TAU+0.036*ripple)-0.5);
    let breaker = (1.0-smoothstep(0.03,0.07,crest))*smoothstep(0.1,0.8,ripple+0.3*lace);
    let foam = max(lip,breaker*smoothstep(0.55,0.66,mask)*(1.0-smoothstep(0.75,0.99,mask)));
    let shelf = smoothstep(0.53,0.62,mask) * (1.0-smoothstep(0.62,0.98,mask));
    let shallows = mix(base,sky*vec3(0.055,0.51,0.48),0.68*shelf);
    return mix(base,mix(shallows,sky*vec3(0.81,0.96,0.92),foam*(0.68+0.24*ripple)),nearby);
}
