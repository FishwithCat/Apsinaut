// Active body-fixed axes, distances in active reference radii. Keep this
// layout in sync with lighting::geometry. Two orthonormal bases rotate companion
// vectors to active axes and active vectors to inertial axes, respectively.
struct Sky {
    light: vec4<f32>,
    sun: vec4<f32>,
    companion: vec4<f32>,
    eye_sun: vec4<f32>,
    eye_companion: vec4<f32>,
    x: vec4<f32>,
    y: vec4<f32>,
    z: vec4<f32>,
    ix: vec4<f32>,
    iy: vec4<f32>,
    iz: vec4<f32>,
}
@group(constants::MATERIAL_BIND_GROUP) @binding(2) var<storage, read> sky_data: Sky;

fn natural() -> bool {
    return sky_data.light.w > 0.5;
}

fn globe_sun(world_from_view: mat4x4<f32>) -> vec3<f32> {
    if natural() { return sky_data.light.xyz; }
    return normalize((world_from_view * vec4(-0.78, 0.52, 1.0, 0.0)).xyz);
}

// Uniform solar disk minus the overlapping area of a spherical blocker.
// Small-angle projection uses sines of angular radii. The cross product
// avoids subtracting nearly equal cosines during central eclipses.
fn solar_fraction(p: vec3<f32>, blocker: vec4<f32>) -> f32 {
    let s = sky_data.sun.xyz - p;
    let b = blocker.xyz - p;
    if dot(s,b) <= 0.0 || dot(b,b) >= dot(s,s) { return 1.0; }
    let r = sky_data.sun.w / length(s);
    let q = blocker.w / length(b);
    let d = length(cross(normalize(s),normalize(b)));
    if d >= r + q { return 1.0; }
    if d <= abs(r - q) { return max(0.0,1.0 - q*q/(r*r)); }
    let x = (d*d + r*r - q*q) / (2.0*d);
    let h = sqrt(max(0.0, r*r - x*x));
    let area = r*r*acos(clamp(x/r,-1.0,1.0)) + q*q*acos(clamp((d-x)/q,-1.0,1.0)) - d*h;
    return saturate(1.0 - area/(3.14159265*r*r));
}

fn eclipse(p: vec3<f32>) -> f32 {
    if !natural() { return 1.0; }
    return solar_fraction(p, sky_data.companion);
}
