// Solve for the surface gradient from two screen-space directions. A
// triangle of constant elevation has zero gradient, even on a curved Earth.
fn downhill(position_m: vec3<f32>, height_m: f32) -> vec3<f32> {
    let dx = dpdx(position_m);
    let dy = dpdy(position_m);
    let area = cross(dx, dy);
    let gradient = cross(dy, area) * dpdx(height_m) + cross(area, dx) * dpdy(height_m);
    return -gradient / max(dot(area, area), 1e-12);
}

fn hillshade(color: vec3<f32>, slope: vec3<f32>, key: vec3<f32>, shelter: f32) -> vec3<f32> {
    // Most regional slopes are very shallow. Roll off the contrast above
    // a 0.7 percent grade and keep cool sky fill on the lee side.
    let facing = dot(slope, key);
    let contrast = facing * inverseSqrt(facing * facing + 0.007 * 0.007);
    let shadow = vec3(0.92, 0.85, 0.73) * min(contrast, 0.0);
    let highlight = vec3(2.05, 1.17, 0.46) * max(contrast, 0.0);
    // Limit extra light on snow and pale rock to the remaining headroom.
    let room = max(vec3(0.001), 1.0 - color);
    let gain = color * highlight;
    let lit = color * (1.0 + shadow) + gain * room / (room + gain);
    let occlusion = smoothstep(0.0, 0.011, shelter);
    return lit * (1.0 - occlusion * vec3(0.48, 0.40, 0.29));
}
