// A model's albedo and its smaller levels: copy the first level, then area-filter
// the source support of each output texel. Preserve the legacy encoded premultiplied
// values (this correction concerns geometry, not color-space conversion).

@group(0) @binding(0) var source: texture_2d<f32>;

@vertex
fn vs_full(@builtin(vertex_index) vi: u32) -> @builtin(position) vec4<f32> {
    let x = f32(vi & 1u) * 4.0 - 1.0;
    let y = f32(vi >> 1u) * 4.0 - 1.0;
    return vec4<f32>(x, y, 0.0, 1.0);
}

@fragment
fn fs_copy(@builtin(position) pos: vec4<f32>) -> @location(0) vec4<f32> {
    return textureLoad(source, vec2<i32>(pos.xy), 0);
}

@fragment
fn fs_halve(@builtin(position) pos: vec4<f32>) -> @location(0) vec4<f32> {
    let src = textureDimensions(source);
    let dst = max(src / 2u, vec2<u32>(1u));
    let q = vec2<u32>(pos.xy);
    // Keep the exact original arithmetic on the usual even square levels.
    if (all(src == dst * 2u)) {
        let p = vec2<i32>(q * 2u);
        let a = textureLoad(source, p, 0);
        let b = textureLoad(source, p + vec2<i32>(1, 0), 0);
        let c = textureLoad(source, p + vec2<i32>(0, 1), 0);
        let d = textureLoad(source, p + vec2<i32>(1, 1), 0);
        return (a + b + c + d) * 0.25;
    }
    // Exact source-cell intersection weights in the integer coordinate grid
    // whose cell width is dst and output footprint width is src. No edge
    // texel is omitted, including 65->32 and 3->1. At most 3 cells per axis.
    let begin = q * src;
    let end = (q + vec2<u32>(1u)) * src;
    let lo = begin / dst;
    let hi = (end + dst - vec2<u32>(1u)) / dst;
    var result = vec4<f32>(0.0);
    for (var y = lo.y; y < hi.y; y++) {
        let wy = min(end.y, (y + 1u) * dst.y) - max(begin.y, y * dst.y);
        for (var x = lo.x; x < hi.x; x++) {
            let wx = min(end.x, (x + 1u) * dst.x) - max(begin.x, x * dst.x);
            result += textureLoad(source, vec2<i32>(i32(x), i32(y)), 0) * f32(wx * wy);
        }
    }
    return result / f32(src.x * src.y);
}
