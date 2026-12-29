// Pictures laid in the canvas's space, over the canvas and round it, each a quad through the view;
// and the box and nodes they are arranged by, drawn in the target's own pixels.

struct BoardView {
    // canvas pixels to target pixels: (a, b, c, d) ...
    m0: vec4<f32>,
    // ... (e, f); 1 when the target encodes sRGB itself; how many target pixels a picture's pixel
    // takes before each shows as a square of its own
    m1: vec4<f32>,
    // 2 / the target's width and height; 1 to show colours through the look below; final sRGB study
    size: vec4<f32>,
    // sRGB to the target's colours, in linear light: three rows, c0.w 1 to apply them
    c0: vec4<f32>,
    c1: vec4<f32>,
    c2: vec4<f32>,
    // a look the colours go through, in linear light: three weights and what is added
    l0: vec4<f32>,
    l1: vec4<f32>,
    l2: vec4<f32>,
}

@group(0) @binding(0) var<uniform> view: BoardView;
@group(1) @binding(0) var picture: texture_2d<f32>;
@group(1) @binding(1) var smp: sampler;

fn srgb_to_linear(c: vec3<f32>) -> vec3<f32> {
    let lo = c / 12.92;
    let hi = pow((max(c, vec3<f32>(0.0)) + 0.055) / 1.055, vec3<f32>(2.4));
    return select(hi, lo, c <= vec3<f32>(0.04045));
}

fn linear_to_srgb(c: vec3<f32>) -> vec3<f32> {
    let lo = c * 12.92;
    let hi = 1.055 * pow(max(c, vec3<f32>(1e-9)), vec3<f32>(1.0 / 2.4)) - 0.055;
    return select(hi, lo, c <= vec3<f32>(0.0031308));
}

// BEGIN VIEW STUDY
// Centore (2011), Eq.12, corrected diffuser-relative neutral Y.
// Classification uses the midpoints in Munsell VALUE; <= 4 comparisons
// for the 11-level study. No per-pixel document allocation/readback.
fn study_neutral_y(v: f32) -> f32 {
    return v * (1.1914 + v * (-0.22533 + v * (0.23352 + v * (-0.020484 + v * 0.00081939)))) / 100.0;
}
// One guarded bisection step; the maximum four steps are written out so display
// specialization never retains a dynamic fragment loop.
fn study_neutral_step(y: f32, n: u32, bounds: vec2<u32>) -> vec2<u32> {
    if (bounds.x >= bounds.y) { return bounds; }
    let mid = (bounds.x + bounds.y) / 2u;
    let boundary = study_neutral_y(10.0 * (f32(mid) + 0.5) / f32(n - 1u));
    if (y >= boundary) { return vec2<u32>(mid + 1u, bounds.y); }
    return vec2<u32>(bounds.x, mid);
}
fn studied(rgb: vec3<f32>, mode: u32) -> vec3<f32> {
    if (mode == 0u || mode > 9u) { return rgb; }
    let lin = srgb_to_linear(clamp(rgb, vec3<f32>(0.0), vec3<f32>(1.0)));
    var changed = lin;
    if (mode <= 3u) {
        let n = select(select(11u, 5u, mode == 2u), 3u, mode == 1u);
        let y = dot(lin, vec3<f32>(0.2126390058715104, 0.7151686787677560, 0.0721923153607337));
        var bounds = vec2<u32>(0u, n - 1u);
        bounds = study_neutral_step(y, n, bounds);
        bounds = study_neutral_step(y, n, bounds);
        bounds = study_neutral_step(y, n, bounds);
        bounds = study_neutral_step(y, n, bounds);
        changed = vec3<f32>(study_neutral_y(10.0 * f32(bounds.x) / f32(n - 1u)));
    } else {
        // Machado et al. (2009) tabulated 0.5 and 1.0 linear-sRGB
        // matrices. Tritan anomaly is not complete S-cone loss.
        switch mode {
        case 4u: { changed = vec3<f32>(dot(vec3<f32>(0.458064, 0.679578, -0.137642), lin), dot(vec3<f32>(0.092785, 0.846313, 0.060902), lin), dot(vec3<f32>(-0.007494, -0.016807, 1.024301), lin)); }
        case 5u: { changed = vec3<f32>(dot(vec3<f32>(0.152286, 1.052583, -0.204868), lin), dot(vec3<f32>(0.114503, 0.786281, 0.099216), lin), dot(vec3<f32>(-0.003882, -0.048116, 1.051998), lin)); }
        case 6u: { changed = vec3<f32>(dot(vec3<f32>(0.547494, 0.607765, -0.155259), lin), dot(vec3<f32>(0.181692, 0.781742, 0.036566), lin), dot(vec3<f32>(-0.010410, 0.027275, 0.983136), lin)); }
        case 7u: { changed = vec3<f32>(dot(vec3<f32>(0.367322, 0.860646, -0.227968), lin), dot(vec3<f32>(0.280085, 0.672501, 0.047413), lin), dot(vec3<f32>(-0.011820, 0.042940, 0.968881), lin)); }
        case 8u: { changed = vec3<f32>(dot(vec3<f32>(1.017277, 0.027029, -0.044306), lin), dot(vec3<f32>(-0.006113, 0.958479, 0.047634), lin), dot(vec3<f32>(0.006379, 0.248708, 0.744913), lin)); }
        case 9u: { changed = vec3<f32>(dot(vec3<f32>(1.255528, -0.076749, -0.178779), lin), dot(vec3<f32>(-0.078411, 0.930809, 0.147602), lin), dot(vec3<f32>(0.004733, 0.691367, 0.303900), lin)); }
            default: {}
        }
    }
    return linear_to_srgb(clamp(changed, vec3<f32>(0.0), vec3<f32>(1.0)));
}
// END VIEW STUDY

fn to_clip(p: vec2<f32>) -> vec4<f32> {
    return vec4<f32>(p.x * view.size.x - 1.0, 1.0 - p.y * view.size.y, 0.0, 1.0);
}

fn corner(vi: u32) -> vec2<f32> {
    var corners = array<vec2<f32>, 6>(
        vec2<f32>(0.0, 0.0), vec2<f32>(1.0, 0.0), vec2<f32>(1.0, 1.0),
        vec2<f32>(0.0, 0.0), vec2<f32>(1.0, 1.0), vec2<f32>(0.0, 1.0),
    );
    return corners[vi % 6u];
}

// ---- the pictures ----

struct PictureIn {
    // its own pixels to canvas pixels: (a, b, c, d), then (e, f) and its size
    @location(0) m: vec4<f32>,
    @location(1) at: vec4<f32>,
    // what shows of it: left, top, width and height, shares of it
    @location(2) crop: vec4<f32>,
    // its opacity, its saturation, 1 where its texture holds every pixel it came with
    @location(3) look: vec4<f32>,
}

struct PictureOut {
    @builtin(position) pos: vec4<f32>,
    // where in the picture, its own pixels
    @location(0) own: vec2<f32>,
    // what shows of it, its own pixels: left, top, right, bottom
    @location(1) @interpolate(flat) shows: vec4<f32>,
    // how far in it a target pixel goes, across and down, its own pixels (a flat map: the same all
    // over it, so worked out here rather than by the GPU's derivatives, which some get wrong)
    @location(2) @interpolate(flat) pace: vec4<f32>,
    @location(3) @interpolate(flat) size: vec2<f32>,
    @location(4) @interpolate(flat) look: vec4<f32>,
}

@vertex
fn vs_picture(@builtin(vertex_index) vi: u32, i: PictureIn) -> PictureOut {
    let size = i.at.zw;
    let low = i.crop.xy * size;
    let high = low + i.crop.zw * size;
    // its axes as the target shows them, for the target pixel its edges are smoothed over
    let m = mat2x2<f32>(view.m0.xy, view.m0.zw) * mat2x2<f32>(i.m.xy, i.m.zw);
    let grow = vec2<f32>(1.0 / max(length(m[0]), 1e-6), 1.0 / max(length(m[1]), 1e-6));
    let c = corner(vi);
    let own = mix(low, high, c) + (c * 2.0 - 1.0) * grow;
    let canvas = mat2x2<f32>(i.m.xy, i.m.zw) * own + i.at.xy;
    let target_at = mat2x2<f32>(view.m0.xy, view.m0.zw) * canvas + view.m1.xy;
    let area = m[0].x * m[1].y - m[1].x * m[0].y;
    let per = select(1.0 / area, 0.0, abs(area) < 1e-12);
    var o: PictureOut;
    o.pos = to_clip(target_at);
    o.own = own;
    o.pace = vec4<f32>(m[1].y, -m[0].y, -m[1].x, m[0].x) * per;
    o.shows = vec4<f32>(low, high);
    o.size = size;
    o.look = i.look;
    return o;
}

@fragment
fn fs_picture(i: PictureOut) -> @location(0) vec4<f32> {
    let dx = i.pace.xy;
    let dy = i.pace.zw;
    // how far in from each edge, target pixels
    let px = vec2<f32>(max(length(vec2<f32>(dx.x, dy.x)), 1e-9), max(length(vec2<f32>(dx.y, dy.y)), 1e-9));
    let inside = min(i.own - i.shows.xy, i.shows.zw - i.own) / px;
    let cover = clamp(inside.x + 0.5, 0.0, 1.0) * clamp(inside.y + 0.5, 0.0, 1.0);
    // (its own pixels at its edges, never those a crop leaves out)
    let own = clamp(i.own, i.shows.xy, i.shows.zw);
    // the level whose pixels are as big as the target's
    let texels = vec2<f32>(textureDimensions(picture)) / i.size;
    let across = max(length(dx * texels), length(dy * texels));
    var c = textureSampleLevel(picture, smp, own / i.size, log2(max(across, 1.0)));
    if (i.look.z > 0.5 && max(px.x, px.y) * view.m1.w <= 1.001) {
        let last = vec2<i32>(textureDimensions(picture)) - 1;
        c = textureLoad(picture, clamp(vec2<i32>(floor(own)), vec2<i32>(0), last), 0);
    }
    let shown = cover * i.look.x;
    // (no early return: some phones' drivers draw a shader that reads images wrongly after one, #153)
    var rgb = c.rgb / max(c.a, 1e-6);
    // towards its greys
    let grey = dot(rgb, vec3<f32>(0.34375, 0.5, 0.15625));
    rgb = clamp(mix(vec3<f32>(grey), rgb, i.look.y), vec3<f32>(0.0), vec3<f32>(1.0));
    if (view.size.z > 0.5) {
        let lin = srgb_to_linear(rgb);
        let through = vec3<f32>(
            dot(view.l0.xyz, lin) + view.l0.w,
            dot(view.l1.xyz, lin) + view.l1.w,
            dot(view.l2.xyz, lin) + view.l2.w,
        );
        rgb = linear_to_srgb(clamp(through, vec3<f32>(0.0), vec3<f32>(1.0)));
    }
    if (view.c0.w > 0.5) {
        let lin = srgb_to_linear(rgb);
        let moved = vec3<f32>(dot(view.c0.xyz, lin), dot(view.c1.xyz, lin), dot(view.c2.xyz, lin));
        rgb = linear_to_srgb(clamp(moved, vec3<f32>(0.0), vec3<f32>(1.0)));
    }
    rgb = studied(rgb, u32(view.size.w));
    if (view.m1.z > 0.5) {
        rgb = srgb_to_linear(rgb);
    }
    let a = select(0.0, c.a * shown, c.a > 0.0 && shown > 0.0);
    return vec4<f32>(rgb * a, a);
}

// ---- the box and its nodes ----

struct MarkIn {
    // from where to where, target pixels
    @location(0) ends: vec4<f32>,
    // half its width, and how much of that is its rim
    @location(1) width: vec4<f32>,
    // its colour and its rim's, sRGB and how much they cover
    @location(2) colour: vec4<f32>,
    @location(3) rim: vec4<f32>,
}

struct MarkOut {
    @builtin(position) pos: vec4<f32>,
    @location(0) at: vec2<f32>,
    @location(1) @interpolate(flat) ends: vec4<f32>,
    @location(2) @interpolate(flat) width: vec4<f32>,
    @location(3) @interpolate(flat) colour: vec4<f32>,
    @location(4) @interpolate(flat) rim: vec4<f32>,
}

@vertex
fn vs_mark(@builtin(vertex_index) vi: u32, i: MarkIn) -> MarkOut {
    let reach = i.width.x + 1.0;
    let along = i.ends.zw - i.ends.xy;
    let long = length(along);
    let x = select(vec2<f32>(1.0, 0.0), along / max(long, 1e-6), long > 1e-6);
    let y = vec2<f32>(-x.y, x.x);
    let c = corner(vi);
    let at = mix(i.ends.xy - x * reach, i.ends.zw + x * reach, c.x) + y * mix(-reach, reach, c.y);
    var o: MarkOut;
    o.pos = to_clip(at);
    o.at = at;
    o.ends = i.ends;
    o.width = i.width;
    o.colour = i.colour;
    o.rim = i.rim;
    return o;
}

@fragment
fn fs_mark(i: MarkOut) -> @location(0) vec4<f32> {
    let along = i.ends.zw - i.ends.xy;
    let t = clamp(dot(i.at - i.ends.xy, along) / max(dot(along, along), 1e-6), 0.0, 1.0);
    let out = length(i.at - i.ends.xy - along * t);
    let cover = clamp(i.width.x - out + 0.5, 0.0, 1.0);
    let within = clamp(i.width.x - i.width.y - out + 0.5, 0.0, 1.0);
    let c = mix(i.rim, i.colour, within);
    var rgb = c.rgb;
    if (view.m1.z > 0.5) {
        rgb = srgb_to_linear(rgb);
    }
    let a = c.a * cover;
    return vec4<f32>(rgb * a, a);
}
