// Earth-centered positions and path lengths in meters. The input radiances
// are linear RGB. The atmosphere is spherical and horizontally homogeneous.
const EARTH_RADIUS = 6371000.0;
const TOP = EARTH_RADIUS + 100000.0;
const BETA_R = vec3(5.802e-6, 13.558e-6, 33.100e-6);
const BETA_M = 3.996e-6;
const MIE_EXTINCTION = 4.440e-6;
const OZONE = vec3(0.650e-6, 1.881e-6, 0.085e-6);

// Both vectors point toward the same Sun. W selects natural light (1)
// or the original studio setup (0) for the reference captures.
struct SolarLight {
    earth: vec4<f32>,
    launch: vec4<f32>,
}
@group(constants::MATERIAL_BIND_GROUP) @binding(2) var<storage, read> solar: SolarLight;

fn natural() -> bool {
    return solar.earth.w > 0.5;
}

fn launch_sun() -> vec3<f32> {
    return select(normalize(vec3(0.67, 0.67, -0.33)), solar.launch.xyz, natural());
}

fn globe_sun(world_from_view: mat4x4<f32>) -> vec3<f32> {
    if natural() { return solar.earth.xyz; }
    return normalize((world_from_view * vec4(-0.78, 0.52, 1.0, 0.0)).xyz);
}

// Artistic diffuse skylight fades through twilight. Keep a little blue
// ambient light on the night side for silhouettes and dark adaptation.
fn skylight(elevation_sine: f32) -> vec3<f32> {
    let twilight = smoothstep(-0.15, 0.055, elevation_sine);
    let day = smoothstep(-0.02, 0.38, elevation_sine);
    return mix(vec3(0.009,0.015,0.034),vec3(0.38,0.43,0.56),twilight)
         + day * vec3(0.62,0.57,0.44);
}

// Shared natural exposure for the globe, launch frame and orbital palette.
// Direct light already includes solar transmittance and planetary occlusion.
fn surface_light(sky: vec3<f32>, direct: vec3<f32>, incidence: f32) -> vec3<f32> {
    return vec3(0.20,0.26,0.38)*sky + max(incidence,0.0)*direct*vec3(1.12,1.10,1.08);
}

fn sky_background(eye: vec3<f32>, ray: vec3<f32>, sun: vec3<f32>, stars: vec3<f32>) -> vec3<f32> {
    let space = smoothstep(4500.0,42000.0,length(eye)-EARTH_RADIUS);
    let night = 1.0-smoothstep(-0.18,0.01,dot(normalize(eye),sun));
    // Solar angular radius ~0.267 degrees. Atmosphere attenuates the disk
    // along the same path as starlight, and opaque terrain occludes it.
    let disk = 1.0-smoothstep(0.0041,0.0052,length(ray-sun));
    return stars * max(space,night) + vec3(16.0,15.5,14.8)*disk;
}

fn density(p: vec3<f32>) -> vec3<f32> {
    let h = max(0.0, length(p) - EARTH_RADIUS);
    return vec3(exp(-h / 8000.0), exp(-h / 1200.0),
                saturate(1.0 - abs(h - 25000.0) / 15000.0));
}

fn extinction(column: vec3<f32>) -> vec3<f32> {
    return BETA_R * column.x + MIE_EXTINCTION * column.y + OZONE * column.z;
}

// Integrate the sun path separately at each sample. Quadratic spacing puts
// most samples near the denser lower end of an upward path.
fn sunlight(p: vec3<f32>, sun: vec3<f32>) -> vec3<f32> {
    let along = dot(p, sun);
    let impact2 = dot(p, p) - along * along;
    if along < 0.0 && impact2 < EARTH_RADIUS * EARTH_RADIUS {
        return vec3(0.0);
    }
    let distance = max(0.0, sqrt(max(0.0, TOP * TOP - impact2)) - along);
    var column = vec3(0.0);
    var start = 0.0;
    for (var j = 1; j <= 8; j++) {
        let u = f32(j) / 8.0;
        let end = distance * u * u;
        column += density(p + sun * (0.5 * (start + end))) * (end - start);
        start = end;
    }
    return exp(-extinction(column));
}

// Single scattering along the visible part of a ray. The phase functions
// integrate to one over the sphere (Rayleigh and Cornette-Shanks, g = 0.8).
fn atmosphere(eye: vec3<f32>, ray: vec3<f32>, limit: f32, sun: vec3<f32>,
              background: vec3<f32>) -> vec3<f32> {
    let closest = -dot(eye, ray);
    let tangent = cross(eye, ray);
    let disc = TOP * TOP - dot(tangent, tangent);
    if disc <= 0.0 { return background; }
    let half_path = sqrt(disc);
    let entry = max(0.0, closest - half_path);
    let exit = min(limit, closest + half_path);
    if exit <= entry { return background; }

    let mu = clamp(dot(ray, sun), -1.0, 1.0);
    let rayleigh = 0.0596831 * (1.0 + mu * mu);
    let g = 0.8;
    let mie = rayleigh * 2.0 * (1.0 - g*g) / ((2.0 + g*g) * pow(1.0 + g*g - 2.0*g*mu, 1.5));
    var transmittance = vec3(1.0);
    var scattered = vec3(0.0);
    var start = entry;
    for (var i = 1; i <= 24; i++) {
        // Cluster samples at the ends for steep rays through the boundary layer.
        let u = f32(i) / 24.0;
        let end = mix(entry, exit, u*u*(3.0 - 2.0*u));
        let p = eye + ray * (0.5 * (start + end));
        let rho = density(p);
        let sigma = extinction(rho);
        let step_t = exp(-sigma * (end - start));
        let source = BETA_R * (rho.x * rayleigh) + BETA_M * (rho.y * mie);
        scattered += transmittance * sunlight(p, sun) * source * (1.0 - step_t) / max(sigma,vec3(1e-12));
        transmittance *= step_t;
        start = end;
    }
    // Relative solar irradiance in the scene's exposure.
    return transmittance * background + 9.0 * scattered;
}
