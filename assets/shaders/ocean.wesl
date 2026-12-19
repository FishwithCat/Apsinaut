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

// Launch-frame meters and directions. Blend projections around the sphere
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

// Piecewise linear noise for broken crests and the edge of the wash.
fn chop(p: vec2<f32>) -> f32 {
    let hi = dot(fract(p),vec2(1.0)) > 1.0;
    let corner = floor(p) + select(0.0,1.0,hi);
    let uv = abs(p-corner);
    let sign = select(1.0,-1.0,hi);
    let x = corner.x + vec3(0.0,sign,0.0);
    let y = corner.y + vec3(0.0,0.0,sign);
    let a = fract(x*0.1031 + y*0.11369);
    let v = fract((a+19.19)*a*37.0);
    return v.x + dot(v.yz-v.xx,uv) - 0.5;
}

// The sand uses a coarser, stationary pattern than the water.
fn beach_sand(p: vec2<f32>, px: f32) -> vec3<f32> {
    let q = vec2(p.x + p.y*0.41,p.y - p.x*0.28)/9.0;
    let corner = floor(q);
    let side = step(1.0, dot(fract(q),vec2(1.0)));
    let seed = fract(dot(corner,vec2(0.37,0.71)) + side*0.53);
    let tint = fract(seed*(seed+7.1)*13.0) - 0.5;
    return vec3(0.96,0.72,0.34) * (1.0 + 0.24*tint*smoothstep(0.5,3.0,px));
}

// Streamed terrain only has a water fraction. Keep the wash inside
// the mixed strip and never infer a sandy beach from the height mask.
fn edge_foam(base: vec3<f32>, p: vec3<f32>, mask: f32, width: f32, px: f32, sky: vec3<f32>) -> vec3<f32> {
    let nearby = smoothstep(0.24,1.2,px);
    let phase = TAU * (globals.time/6.0 + 0.13*sin(TAU*dot(p,vec3(19.0,31.0,57.0))/4096.0));
    let ripple = sin(TAU*dot(p,vec3(313.0,-215.0,158.0))/4096.0 - 2.0*phase);
    let edge = mask - 0.56 + 0.024*cos(phase) + 0.009*ripple;
    let aa = max(0.004,0.6*width);
    let foam = 1.0 - smoothstep(0.018-aa,0.018+aa,abs(edge));
    let shelf = smoothstep(0.53,0.62,mask) * (1.0-smoothstep(0.62,0.98,mask));
    let shallows = mix(base,sky*vec3(0.055,0.51,0.48),0.68*shelf);
    return mix(base,mix(shallows,sky*vec3(0.81,0.96,0.92),foam*(0.68+0.24*ripple)),nearby);
}

// WorldCover signed shore distance in meters, positive inland. Shade both
// sides of the same cut so the leading edge can wash up onto the sand.
fn surf(base: vec3<f32>, p: vec2<f32>, shore: f32, width: f32, px: f32,
        light: vec3<f32>, sky: vec3<f32>) -> vec3<f32> {
    let visible = smoothstep(0.16,1.3,px);
    if visible == 0.0 || shore > 6.0 || shore < -31.0 { return base; }
    let t = globals.time;
    let along = dot(p, vec2(0.74,-0.67));
    let phase = TAU * (t/6.0 + 0.085*sin(along*0.19) + 0.04*sin(along*0.53));
    let retreat = cos(phase);
    let rough = chop(p*0.63) + 0.45 * chop(p*2.1);
    let edge = 1.47 - 1.12*retreat + 0.46*rough;
    let d = edge - shore;
    let aa = clamp(0.6*width,0.018,1.2);
    let wet = 1.0 - smoothstep(3.7,4.1,shore + 0.46*cos(phase-1.5) - 0.52*rough);
    var color = mix(base,base*vec3(0.66,0.56,0.53),wet * step(0.0,shore));
    let wash = mix(vec3(0.36,0.75,0.59),vec3(0.075,0.58,0.49),smoothstep(0.0,3.0,d));
    color = mix(color, wash*light, smoothstep(-aa,aa,d)*(1.0-smoothstep(-0.3,1.8,-shore)));
    let lace = chop(p*1.7 + vec2(0.0,retreat)) + 0.52*chop(p*4.8);
    let lip = 0.48 + 0.16*retreat + 0.58*lace;
    let foam = smoothstep(-aa,aa,d) * (1.0-smoothstep(lip-aa,lip+aa,d));
    let flecks = smoothstep(0.21,0.37,lace) * smoothstep(0.0,0.3,d)
               * (1.0-smoothstep(0.5,1.65,d));
    let run = fract(-shore/12.0 + phase/TAU + 0.07*rough + 0.35);
    let crest = abs(run-0.5)*12.0;
    let breaker = (1.0-smoothstep(0.24-aa,0.26+aa,crest - 0.41*lace)) * smoothstep(-0.28,0.16,lace+rough)
                * smoothstep(0.0,1.6,-shore) * (1.0-smoothstep(5.0,31.0,-shore));
    let white = vec3(0.86,1.0,0.95) * mix(light,sky,0.55);
    return mix(base,mix(color,white,max(max(foam,flecks),breaker)),visible);
}
