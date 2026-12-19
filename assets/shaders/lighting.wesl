// Packed by lighting::geometry. Distances in active reference radii.
struct Instance {
    center: vec4<f32>, // body-relative center and physical radius
    eye: vec4<f32>,    // camera-relative center and atmosphere flag
    x: vec4<f32>,
    y: vec4<f32>,
    z: vec4<f32>,
}
struct Sky {
    light: vec4<f32>,
    info: vec4<f32>, // observer slot, light slot, short and long cycle angles
    ix: vec4<f32>, // inertial X column, normalized auroral activity
    iy: vec4<f32>,
    iz: vec4<f32>,
    bodies: array<Instance>,
}
@group(constants::MATERIAL_BIND_GROUP) @binding(2) var<storage, read> sky_data: Sky;

fn observer() -> u32 { return u32(sky_data.info.x); }

fn source() -> vec4<f32> { return sky_data.bodies[u32(sky_data.info.y)].center; }

fn basis(i: u32) -> mat3x3<f32> {
    let b = sky_data.bodies[i];
    return mat3x3(b.x.xyz,b.y.xyz,b.z.xyz);
}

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
    let s = source().xyz - p;
    let b = blocker.xyz - p;
    if dot(s,b) <= 0.0 || dot(b,b) >= dot(s,s) { return 1.0; }
    let r = source().w / length(s);
    let q = blocker.w / length(b);
    let d = length(cross(normalize(s),normalize(b)));
    if d >= r + q { return 1.0; }
    if d <= abs(r - q) { return max(0.0,1.0 - q*q/(r*r)); }
    let x = (d*d + r*r - q*q) / (2.0*d);
    let h = sqrt(max(0.0, r*r - x*x));
    let area = r*r*acos(clamp(x/r,-1.0,1.0)) + q*q*acos(clamp((d-x)/q,-1.0,1.0)) - d*h;
    return saturate(1.0 - area/(3.14159265*r*r));
}

// Skip the receiving surface and the emitter. Overlapping penumbras
// from multiple blockers are approximated by independent transmissions.
fn visibility(p: vec3<f32>, receiver: u32) -> f32 {
    var transmission = 1.0;
    for (var i = 0u; i < arrayLength(&sky_data.bodies); i++) {
        if i != receiver && i != u32(sky_data.info.y) {
            transmission *= solar_fraction(p,sky_data.bodies[i].center);
        }
    }
    return transmission;
}

fn eclipse(p: vec3<f32>) -> f32 {
    if !natural() { return 1.0; }
    return visibility(p,observer());
}
