
// Original experimental shader suffix; concatenated only inside cfg(test) GPU probe.
@fragment
fn fs_height(i: HeightOut) -> @location(0) vec4<f32> {
    return height_sample(i);
}
@fragment
fn fs_oil_amount(i: HeightOut) -> @location(0) vec4<f32> {
    let sampled_tip = height_sample(i);
    let grey = clamp(sampled_tip.r / max(sampled_tip.a, 1e-5), 0.0, 1.0);
    let amount = clamp(sampled_tip.a * (0.25 + 0.75 * grey), 0.0, 1.0);
    return vec4<f32>(amount);
}
fn oil_amount(at: vec2<i32>) -> f32 {
    let max_at = vec2<i32>(textureDimensions(height)) - vec2<i32>(1);
    return textureLoad(height, clamp(at, vec2<i32>(0), max_at), 0).r;
}
fn oil_srgb_decode(c: vec3<f32>) -> vec3<f32> {
    return select(pow((c + 0.055) / 1.055, vec3<f32>(2.4)), c / 12.92, c <= vec3<f32>(0.04045));
}
fn oil_srgb_encode(c: vec3<f32>) -> vec3<f32> {
    return select(1.055 * pow(c, vec3<f32>(1.0 / 2.4)) - 0.055, c * 12.92, c <= vec3<f32>(0.0031308));
}
@fragment
fn fs_oil_relief(@builtin(position) pos: vec4<f32>) -> @location(0) vec4<f32> {
    let at = vec2<i32>(pos.xy);
    let c = textureLoad(paint, at, 0);
    if (c.a <= 0.0) { return vec4<f32>(0.0); }
    let dx = (oil_amount(at + vec2<i32>(1, 0)) - oil_amount(at - vec2<i32>(1, 0))) * 0.5;
    let dy = (oil_amount(at + vec2<i32>(0, 1)) - oil_amount(at - vec2<i32>(0, 1))) * 0.5;
    if (dx == 0.0 && dy == 0.0) { return c; }
    let n = normalize(vec3<f32>(-4.0 * dx, -4.0 * dy, 1.0));
    let light = normalize(vec3<f32>(-0.45, -0.35, 1.0));
    let shade = clamp((0.45 + 0.55 * max(dot(n, light), 0.0)) / (0.45 + 0.55 * light.z), 0.45, 1.45);
    let straight = clamp(c.rgb / c.a, vec3<f32>(0.0), vec3<f32>(1.0));
    let linear_rgb = clamp(oil_srgb_decode(straight) * shade, vec3<f32>(0.0), vec3<f32>(1.0));
    return vec4<f32>(oil_srgb_encode(linear_rgb) * c.a, c.a);
}
