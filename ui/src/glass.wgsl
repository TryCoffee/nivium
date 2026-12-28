// Glass: the window's soft background, panes that lie on it, and the page's opening. One quad each. Frosted glass is `fs`,
// True glass is `liquid`. Colours are worked out as they are seen (sRGB) and made linear at the end, where the window
// wants that.

override LINEAR: bool = true;

struct In {
    @location(0) pane: vec4<f32>,    // place in the window: x, y, width, height (pixels)
    @location(1) shape: vec4<f32>,   // corner radius (pixels), pixels per point, opacity, 1 for the background itself
    @location(2) tone: vec4<f32>,    // what is behind goes from 0..1 to x..y; saturation; how sunk in the pane is
    @location(3) light: vec4<f32>,   // glow at the lower edge, bright rim, shadow, its radius (pixels)
    @location(4) window: vec4<f32>,  // the window's size (pixels), how far down the shadow falls (pixels), and for True
                                     // glass: how readily two bodies flow into one (pixels)
    // True glass only:
    @location(5) frame: vec4<f32>,   // where the picture lies: x, y, width, height (pixels)
    @location(6) lens: vec4<f32>,    // how far the edge bends, how wide it is (points), how far colours part, blur (level)
    @location(7) press: vec4<f32>,   // light where it is pressed: x, y (pixels), strength, radius (pixels)
    @location(8) other: vec4<f32>,   // a second body, or what lies beneath: x, y, width, height (pixels)
    @location(9) beneath: vec4<f32>, // the colour of what lies beneath
};

struct Out {
    @builtin(position) at: vec4<f32>,
    @location(0) @interpolate(flat) pane: vec4<f32>,
    @location(1) @interpolate(flat) shape: vec4<f32>,
    @location(2) @interpolate(flat) tone: vec4<f32>,
    @location(3) @interpolate(flat) light: vec4<f32>,
    @location(4) @interpolate(flat) window: vec4<f32>,
    @location(5) @interpolate(flat) frame: vec4<f32>,
    @location(6) @interpolate(flat) lens: vec4<f32>,
    @location(7) @interpolate(flat) press: vec4<f32>,
    @location(8) @interpolate(flat) other: vec4<f32>,
    @location(9) @interpolate(flat) beneath: vec4<f32>,
};

@group(0) @binding(0) var picture: texture_2d<f32>;
@group(0) @binding(1) var smoothly: sampler;

// The pass's viewport is the pane with room for its shadow: a triangle over all of it.
@vertex
fn vs(@builtin(vertex_index) i: u32, in: In) -> Out {
    let uv = vec2<f32>(f32((i << 1u) & 2u), f32(i & 2u));
    return Out(vec4<f32>(uv.x * 2.0 - 1.0, 1.0 - uv.y * 2.0, 0.0, 1.0), in.pane, in.shape, in.tone, in.light, in.window, in.frame, in.lens, in.press, in.other, in.beneath);
}

// The picture is tiny; a cubic filter (in four looks) keeps its pixels from showing.
fn behind(p: vec2<f32>, window: vec2<f32>) -> vec3<f32> {
    let size = vec2<f32>(textureDimensions(picture));
    let x = clamp(p / window, vec2<f32>(0.0), vec2<f32>(1.0)) * (size - 1.0);
    let f = fract(x);
    let i = floor(x) + 0.5;
    let w0 = (1.0 - f) * (1.0 - f) * (1.0 - f) / 6.0;
    let w1 = (4.0 - 6.0 * f * f + 3.0 * f * f * f) / 6.0;
    let w3 = f * f * f / 6.0;
    let w2 = 1.0 - w0 - w1 - w3;
    let a = (i - 1.0 + w1 / (w0 + w1)) / size;
    let b = (i + 1.0 + w3 / (w2 + w3)) / size;
    let g = w0 + w1;
    let up = mix(textureSampleLevel(picture, smoothly, vec2<f32>(b.x, a.y), 0.0).rgb, textureSampleLevel(picture, smoothly, a, 0.0).rgb, g.x);
    let down = mix(textureSampleLevel(picture, smoothly, b, 0.0).rgb, textureSampleLevel(picture, smoothly, vec2<f32>(a.x, b.y), 0.0).rgb, g.x);
    return mix(down, up, g.y);
}

// How far outside the outline `p` (from the middle) is, and which way is out. Corners bend gradually, like those of a
// drop, where there is room for it; pills have round ends.
fn outline(p: vec2<f32>, half: vec2<f32>, radius: f32) -> vec3<f32> {
    let least = min(half.x, half.y);
    let r = min(radius, least);
    let room = clamp((least - r) / max(0.35 * r, 0.01), 0.0, 1.0);
    let reach = max(r * (1.0 + 0.35 * room), 0.01);
    let power = 2.0 + 0.83 * room;
    let q = abs(p) - (half - reach);
    let side = select(vec2<f32>(-1.0), vec2<f32>(1.0), p >= vec2<f32>(0.0));
    if (min(q.x, q.y) <= 0.0) {
        let out = select(vec2<f32>(0.0, 1.0), vec2<f32>(1.0, 0.0), q.x > q.y);
        return vec3<f32>(max(q.x, q.y) - reach, out * side);
    }
    let along = pow(pow(q.x, power) + pow(q.y, power), 1.0 / power);
    let slope = pow(q / along, vec2<f32>(power - 1.0));
    return vec3<f32>((along - reach) / length(slope), normalize(slope) * side);
}

fn bell(x: f32) -> f32 {
    return exp(-x * x);
}

fn shown(c: vec3<f32>, alpha: f32, p: vec2<f32>) -> vec4<f32> {
    // A little noise, less than one step: soft colours show no bands.
    let noise = fract(52.9829189 * fract(dot(p, vec2<f32>(0.06711056, 0.00583715)))) - 0.5;
    var out = clamp(c + noise / 255.0, vec3<f32>(0.0), vec3<f32>(1.0));
    if (LINEAR) {
        out = select(pow((out + 0.055) / 1.055, vec3<f32>(2.4)), out / 12.92, out <= vec3<f32>(0.04045));
    }
    return vec4<f32>(out * alpha, alpha);
}

@fragment
fn fs(in: Out) -> @location(0) vec4<f32> {
    let p = in.at.xy;
    var c = behind(p, in.window.xy);
    if (in.shape.w > 0.5) {
        return shown(c, in.shape.z, p);
    }
    let half = in.pane.zw * 0.5;
    let middle = p - in.pane.xy - half;
    let edge = outline(middle, half, in.shape.x);
    let inside = clamp(0.5 - edge.x, 0.0, 1.0);

    // The shadow, around it only.
    var shadow = 0.0;
    if (in.light.z > 0.0) {
        let away = outline(middle - vec2<f32>(0.0, in.window.z), half, in.shape.x).x;
        shadow = in.light.z / (1.0 + exp(away / (in.light.w * 0.38)));
    }

    // What is behind, in the pane's own range.
    let grey = dot(c, vec3<f32>(0.2126, 0.7152, 0.0722));
    c = in.tone.x + max(mix(vec3<f32>(grey), c, in.tone.z), vec3<f32>(0.0)) * (in.tone.y - in.tone.x);

    // Light from above goes through the pane and gathers at its lower edge.
    let depth = max(-edge.x, 0.0) / in.shape.y;
    let facing = dot(edge.yz, vec2<f32>(-0.22, -0.975));
    let near = max(facing, 0.0);
    let far = max(-facing, 0.0);
    let thick = clamp(min(half.x, half.y) / in.shape.y * 0.9, 4.0, 26.0);
    let turn = 1.0 - smoothstep(0.0, thick, depth);
    c = mix(c, vec3<f32>(1.0), in.light.x * turn * turn * far);
    // The upper edge of something sunk in lies in its own shade.
    c *= 1.0 - in.tone.w * bell(max(depth - 0.4, 0.0) / 1.1) * (1.0 - smoothstep(0.1, 0.8, far));
    let line = 0.62 * bell((depth - 0.5) / 0.62) + 0.30 * exp(-depth / 2.4);
    c = mix(c, vec3<f32>(1.0), clamp(in.light.y * (0.15 + 0.85 * pow(far, 1.2) + 0.10 * near) * line, 0.0, 1.0));

    return (shown(c, inside, p) + vec4<f32>(0.0, 0.0, 0.0, shadow * (1.0 - inside))) * in.shape.z;
}

// The page's opening: what is there goes, transparency included.
@fragment
fn opening(in: Out) -> @location(0) vec4<f32> {
    let half = in.pane.zw * 0.5;
    return vec4<f32>(clamp(0.5 - outline(in.at.xy - in.pane.xy - half, half, in.shape.x).x, 0.0, 1.0));
}

// ---------------------------------------------------------------- True glass
//
// The lens, its rim and the way two bodies flow into one follow rust-glass, Copyright (c) 2026 Mohammad Amara, used under
// the MIT license (ui/licenses/rust-glass.txt).
//
// A pane is flat in its middle and curves down at its edge. There it bends what is behind it: the edge shows what lies
// further in, squeezed together, and red bends more than blue.

// The picture at one of its sizes (each half of the one before), through a cubic filter in four looks.
fn level(uv: vec2<f32>, lod: f32) -> vec3<f32> {
    let size = vec2<f32>(textureDimensions(picture, i32(lod)));
    let x = clamp(uv, vec2<f32>(0.0), vec2<f32>(1.0)) * size - 0.5;
    let f = fract(x);
    let i = floor(x);
    let w0 = (1.0 - f) * (1.0 - f) * (1.0 - f) / 6.0;
    let w1 = (4.0 - 6.0 * f * f + 3.0 * f * f * f) / 6.0;
    let w3 = f * f * f / 6.0;
    let g = w0 + w1;
    let a = (i - 0.5 + w1 / g) / size;
    let b = (i + 1.5 + w3 / (1.0 - g)) / size;
    let up = mix(textureSampleLevel(picture, smoothly, vec2<f32>(b.x, a.y), lod).rgb, textureSampleLevel(picture, smoothly, a, lod).rgb, g.x);
    let down = mix(textureSampleLevel(picture, smoothly, b, lod).rgb, textureSampleLevel(picture, smoothly, vec2<f32>(a.x, b.y), lod).rgb, g.x);
    return mix(down, up, g.y);
}

// What lies behind the glass there, this far out of focus.
fn seen(in: Out, p: vec2<f32>, lod: f32) -> vec3<f32> {
    let uv = (p - in.frame.xy) / in.frame.zw;
    let l = floor(lod);
    var c = level(uv, l);
    if (lod - l > 0.02) {
        c = mix(c, level(uv, l + 1.0), lod - l);
    }
    if (in.beneath.a > 0.0) {
        let half = in.other.zw * 0.5;
        c = mix(c, in.beneath.rgb, in.beneath.a * clamp(0.5 - outline(p - in.other.xy - half, half, half.y).x, 0.0, 1.0));
    }
    return c;
}

// How far outside the glass `p` is, which way is out, and half its thickness. Two bodies close to each other are one, with
// a neck between them, like drops.
fn body(in: Out, p: vec2<f32>) -> vec4<f32> {
    let half = in.pane.zw * 0.5;
    let one = outline(p - in.pane.xy - half, half, in.shape.x);
    let least = min(half.x, half.y);
    if (in.window.w <= 0.0) {
        return vec4<f32>(one, least);
    }
    let half2 = in.other.zw * 0.5;
    let two = outline(p - in.other.xy - half2, half2, in.shape.x);
    let t = clamp(0.5 + 0.5 * (two.x - one.x) / in.window.w, 0.0, 1.0);
    let out = mix(two.yz, one.yz, t);
    let far = mix(two.x, one.x, t) - in.window.w * t * (1.0 - t);
    return vec4<f32>(far, out / max(length(out), 0.0001), mix(min(half2.x, half2.y), least, t));
}

// A quarter circle's slope: 1 at the rim, falling steeply to 0 where the flat part begins.
fn bevel(t: f32) -> f32 {
    let u = 1.0 - clamp(t, 0.0, 1.0);
    return 1.0 - sqrt(max(1.0 - u * u, 0.0));
}

@fragment
fn liquid(in: Out) -> @location(0) vec4<f32> {
    let p = in.at.xy;
    if (in.shape.w > 0.5) {
        return shown(level((p - in.frame.xy) / in.frame.zw, 0.0), in.shape.z, p);
    }
    let point = in.shape.y;
    let edge = body(in, p);
    let inside = clamp(0.5 - edge.x, 0.0, 1.0);
    var shadow = 0.0;
    if (in.light.z > 0.0 && inside < 1.0) {
        shadow = in.light.z / (1.0 + exp(body(in, p - vec2<f32>(0.0, in.window.z)).x / (in.light.w * 0.38)));
        // Where it touches what it lies on.
        shadow = min(shadow + 0.10 * exp(-max(edge.x, 0.0) / (1.2 * point)), 1.0);
    }
    if (inside <= 0.0) {
        return vec4<f32>(0.0, 0.0, 0.0, shadow * in.shape.z);
    }

    // Light comes from above, a little from the left.
    let depth = max(-edge.x, 0.0) / point;
    let facing = dot(edge.yz, vec2<f32>(-0.32, -0.947));
    let near = max(facing, 0.0);
    let far = max(-facing, 0.0);

    // The lens. The rim is clearer than the body. Colours part the other way round where light leaves the glass.
    let bent = bevel(depth / in.lens.y);
    let lod = in.lens.w * mix(0.4, 1.0, smoothstep(0.0, in.lens.y, depth));
    var c: vec3<f32>;
    if (bent > 0.004) {
        let shift = -edge.yz * bent * in.lens.x * point;
        let part = in.lens.z * mix(1.0, -0.55, smoothstep(0.0, 0.5, far));
        c = vec3<f32>(seen(in, p + shift * (1.0 + part), lod).r, seen(in, p + shift, lod).g, seen(in, p + shift * (1.0 - part), lod).b);
    } else {
        c = seen(in, p, lod);
    }

    // What is behind, in the pane's own range.
    let grey = dot(c, vec3<f32>(0.2126, 0.7152, 0.0722));
    c = in.tone.x + max(mix(vec3<f32>(grey), c, in.tone.z), vec3<f32>(0.0)) * (in.tone.y - in.tone.x);

    // A soft shade on the side of the light; across from it, what went through the glass gathers.
    let turn = 1.0 - smoothstep(0.0, clamp(edge.w / point * 0.95, 1.0, 34.0), depth);
    c *= 1.0 - in.tone.w * turn * turn * near;
    c = mix(c, vec3<f32>(1.0), in.light.x * turn * turn * far);

    // A dark line just inside the outline, and the rim that catches the light on top of it.
    let dark = bell(max(depth - 0.18, 0.0) / 0.7);
    c *= 1.0 - 0.45 * dark * min(in.light.y, 1.0) * (1.0 - 0.9 * smoothstep(0.1, 0.8, far)) * (1.0 - 0.8 * smoothstep(0.55, 0.95, near));
    let line = 0.55 * bell((depth - 0.55) / 0.68) + 0.36 * exp(-depth / 3.0);
    let halo = 0.4 * exp(-depth / 2.0) * smoothstep(0.0, 0.5, far);
    let toward = min(pow(near, 1.6) * 0.75 + pow(far, 1.2), 1.0);
    c = mix(c, vec3<f32>(1.0), clamp(in.light.y * ((0.22 + 0.78 * toward) * line + toward * halo), 0.0, 1.0));

    // Pressed: light spreads from there, and the rim nearby catches it.
    if (in.press.z > 0.002) {
        let q = (p - in.press.xy) / in.press.w;
        let w = in.press.z * exp(-dot(q, q) * 1.6);
        c = mix(c, vec3<f32>(1.0), clamp(w * (0.30 + 0.6 * line), 0.0, 1.0));
    }
    return (shown(c, inside, p) + vec4<f32>(0.0, 0.0, 0.0, shadow * (1.0 - inside))) * in.shape.z;
}
