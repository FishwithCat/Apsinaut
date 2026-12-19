// Body-fixed unit direction, W selects natural lighting.
@group(constants::MATERIAL_BIND_GROUP) @binding(2) var<storage, read> solar: vec4<f32>;

fn natural() -> bool {
    return solar.w > 0.5;
}

fn globe_sun(world_from_view: mat4x4<f32>) -> vec3<f32> {
    if natural() { return solar.xyz; }
    return normalize((world_from_view * vec4(-0.78, 0.52, 1.0, 0.0)).xyz);
}
