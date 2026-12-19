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
    iy: vec4<f32>, // inertial Y column, photospheric radiance
    iz: vec4<f32>, // inertial Z column, night reference in scene units
    bodies: array<Instance>,
}
@group(constants::MATERIAL_BIND_GROUP) @binding(2) var<storage, read> sky_data: Sky;

fn night_reference() -> f32 { return sky_data.iz.w; }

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

// Scene-linear radiance relative to a white Lambertian surface at 1 AU.
// Distances cancel in the projected solid angle of the illuminating disk.
fn sunlight_scale(p: vec3<f32>, receiver: u32) -> f32 {
    if !natural() { return 1.0; }
    let delta = source().xyz - p;
    return sky_data.iy.w * source().w * source().w / dot(delta,delta) * visibility(p,receiver);
}

fn incident(p: vec3<f32>) -> f32 {
    return sunlight_scale(p,observer());
}

// Shared by distant and local airless terrain. The small, cool residual
// is illustrative indirect light. The camera exposes the entire HDR image.
fn diffuse(direct: f32) -> vec3<f32> {
    return vec3(0.00012,0.00015,0.00021) + vec3(1.04,1.02,1.0) * direct;
}

// A bounded Lommel-Seeliger term softens the falloff at grazing angles
// on dusty surfaces. Apply the same response at every viewing distance.
fn regolith(mu_sun: f32, mu_eye: f32, flux: f32) -> vec3<f32> {
    let scattering = 2.0 / max(1.0,mu_sun + mu_eye);
    return diffuse(mu_sun * flux * mix(1.0,scattering,0.65));
}
