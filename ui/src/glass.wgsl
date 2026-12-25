// True glass: the window's soft background, panes that lie on it, and the page's opening. One quad each. Colours are
// worked out as they are seen (sRGB) and made linear at the end, where the window wants that.

override LINEAR: bool = true;

struct In {
    @location(0) pane: vec4<f32>,    // place in the window: x, y, width, height (pixels)
    @location(1) shape: vec4<f32>,   // corner radius (pixels), pixels per point, opacity, 1 for the background itself
    @location(2) tone: vec4<f32>,    // what is behind goes from 0..1 to x..y; saturation; how sunk in the pane is
    @location(3) light: vec4<f32>,   // glow at the lower edge, bright rim, shadow, its radius (pixels)
    @location(4) window: vec4<f32>,  // the window's size (pixels), how far down the shadow falls (pixels)
};

struct Out {
    @builtin(position) at: vec4<f32>,
    @location(0) @interpolate(flat) pane: vec4<f32>,
    @location(1) @interpolate(flat) shape: vec4<f32>,
    @location(2) @interpolate(flat) tone: vec4<f32>,
    @location(3) @interpolate(flat) light: vec4<f32>,
    @location(4) @interpolate(flat) window: vec4<f32>,
};

@group(0) @binding(0) var picture: texture_2d<f32>;
@group(0) @binding(1) var smoothly: sampler;

// The pass's viewport is the pane with room for its shadow: a triangle over all of it.
@vertex
fn vs(@builtin(vertex_index) i: u32, in: In) -> Out {
    let uv = vec2<f32>(f32((i << 1u) & 2u), f32(i & 2u));
    return Out(vec4<f32>(uv.x * 2.0 - 1.0, 1.0 - uv.y * 2.0, 0.0, 1.0), in.pane, in.shape, in.tone, in.light, in.window);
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
