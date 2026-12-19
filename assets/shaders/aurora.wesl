import package::shaders::lighting::sky_data;

// Fixed 2025 geomagnetic dipole, 80.85 N, 72.76 W on the spherical Earth.
// +X points to 90 E, +Y north, +Z to Greenwich.
const POLE = vec3(-0.1518752, 0.9872754, 0.0471294);
const AURORA_HEIGHT = 310000.0;

// Synthetic curtains. Integer harmonics keep the folds continuous across
// the magnetic longitude seam and both simulation clock phase wraps.
fn curtains(up: vec3<f32>, h: f32, activity: f32) -> vec3<f32> {
    let pole = dot(up, POLE);
    let equator = up - pole * POLE;
    let radius = length(equator);
    // Higher activity moves the oval equatorward. Distances in km.
    let center = 0.347 + 0.105*(activity - 0.5);
    let offset = 6371.0*(radius - center) - 0.17*(h - 115.0);
    if abs(offset) > 620.0 { return vec3(0.0); }
    let a = atan2(equator.x, equator.z) + sign(pole)*0.7;
    let t = sky_data.info.z;
    let drift = sky_data.info.w;
    let wave = sin(4.0*a + drift) + 0.46*sin(9.0*a - 2.0*drift);
    let across = offset + 132.0*wave;
    // Outside the folds even the diffuse glow falls below display precision.
    if abs(across) > 390.0 { return vec3(0.0); }

    // Twist the sheet in a local tangent plane. Rotating both coordinates
    // lets the arc double back and overlap in a single line of sight.
    let phase = 10.0*a + 1.1 + 2.0*drift + 0.35*sin(t + 7.0*a);
    let along = 220.0*sin(phase);
    let y = across - 45.0;
    let spin = (0.65 + 2.1*cos(4.0*a+0.2) + 0.35*sin(3.0*a+t))*exp2(3.6*(cos(phase)-1.0) - y*y/21500.0);
    let b = a + (along*(cos(spin)-1.0) - y*sin(spin))/2200.0;
    let fold = 21.0*b + 1.3*wave + 4.0*drift + 0.55*sin(t);
    let curl = 67.0*b + 1.4*sin(fold) - t;
    let d = along*sin(spin) + y*cos(spin) + 45.0
          + 27.0*sin(fold) + 9.0*sin(curl) + 3.0*sin(2.0*curl+t);
    let fringe = d + 86.0 + 65.0*sin(15.0*b + wave - t) - 18.0*sin(curl);
    let split = smoothstep(-0.6,0.7,sin(13.0*b + 2.0*wave + t));
    let arc = exp2(-d*d/125.0) + 0.48*split*exp2(-fringe*fringe/180.0);
    let glow = 0.048*exp2(-d*d/5500.0);

    // Independent scales for dark gaps, active knots and fine rays.
    let envelope = 0.65*cos(7.0*b + 0.8 - 2.0*drift) + 0.35*cos(16.0*b + wave + t);
    let power = smoothstep(-0.42,0.68,envelope + 0.55*(activity-0.5));
    let rays = 341.0*b + 3.0*sin(curl) + 1.4*sin(155.0*b - t) + 3.0*t;
    let streak = 0.52 + 0.19*sin(rays) + 0.17*sin(2.0*rays + 2.0*t)
               + 0.14*sin(1021.0*b + 2.0*sin(curl) - 4.0*t);
    let knot = 0.7 + 0.3*sin(fold + t);
    let base = 100.0 + (1.0-power)*14.0 + 5.0*(1.0+sin(fold+wave));
    let green = smoothstep(base,base+9.0,h) * (1.0-smoothstep(base+9.0,186.0 + 28.0*knot,h));
    let red = smoothstep(160.0,212.0,h) * (1.0-smoothstep(212.0,310.0,h));
    let core = green * (1.0 - smoothstep(0.0,18.0,abs(h-base-11.0)));
    let color = green*vec3(0.14,0.87,0.27) + core*vec3(0.26,0.46,0.12)
              + red*vec3(0.16,0.025,0.056)*knot*knot*activity;
    return color * (glow + arc*streak) * (0.008 + power*knot);
}

// Integrate one visible interval above the scattering atmosphere. All ray
// distances are in meters. The emission profiles use altitude in km.
fn aurora(eye: vec3<f32>, ray: vec3<f32>, sun: vec3<f32>, start: f32, end: f32,
          earth_radius: f32) -> vec3<f32> {
    if end <= start { return vec3(0.0); }
    let p = eye + start * ray;
    let q = eye + end * ray;
    // Both projections are linear along the ray. Reject whole segments
    // outside the polar caps or entirely in daylight before marching.
    if max(abs(dot(p,POLE)),abs(dot(q,POLE))) < 0.87*earth_radius ||
       min(dot(p,sun),dot(q,sun)) >= 0.0 { return vec3(0.0); }

    let activity = sky_data.ix.w;

    // Keep a fixed spacing to avoid shifting every sample as the path
    // length changes. Cap the cost for grazing rays and clip the final step.
    let distance = end - start;
    let ds = max(4900.0,distance/320.0);
    var light = vec3(0.0);
    for (var s = 0.0; s < distance; s += ds) {
        let width = min(ds,distance-s);
        let point = p + ray * (s + 0.5*width);
        let r = length(point);
        let up = point / r;
        let night = 1.0 - smoothstep(-0.22, -0.025, dot(up,sun));
        light += curtains(up,(r-earth_radius)*0.001,activity) * (night * width);
    }
    return light * (0.000006 + 0.000044*activity);
}
