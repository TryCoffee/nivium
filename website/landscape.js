// The view at the top, alive: the same mountains the browser draws on its start page (ui/src/scene.rs, number for number,
// so that this can take over from the picture without a jump), drawn on the graphics card. Clouds drift, stars twinkle,
// the ridges part as the page scrolls and the moon sets behind them. A meteor now and then at night, birds by day.
// Trees give way to the pointer and swing back.
// `landscape(canvas)` gives null where that cannot be done smoothly; the page keeps its pictures then.
const W = 2560, H = 1440, EDGE = 96, COLUMNS = W + 2 * EDGE, LAYERS = 7;
/** How tall the trees of each layer are, and how many springs a row of them has (`bend`). */
const TALL = [0, 0, 0, 0, 0.016, 0.034, 0.075].map((t) => t * H), WOODS = TALL.findIndex((t) => t), SPRINGS = 192;

const LIGHTS = {
  dark: [
    [0x070b1c, 0x14224a, 0x35507f, 0xf2f0e2, 0x3d5a8a, 0x060a16], [0x141a3a, 0x4a3566, 0xd2735a, 0xffc58a, 0x8d5570, 0x0c0b1b],
    [0x120f2e, 0x3b2a68, 0x9a5f9e, 0xffd9e6, 0x6d4a86, 0x0b0820], [0x04121a, 0x0c3a40, 0x3f8f7c, 0xe6fff2, 0x2c6b66, 0x030d11],
    [0x0b1430, 0x2a3f6d, 0xc98f78, 0xffe0b0, 0x6f6d8c, 0x090e1d],
  ],
  light: [
    [0x4d8fd0, 0x9cc7ea, 0xfbe3c4, 0xfffbe8, 0xc9d8e6, 0x2b4a5c], [0x5b86b8, 0xc6bfc0, 0xffcf94, 0xfff1cf, 0xe5c3a2, 0x3f3a44],
    [0x7d8fc4, 0xd9b4cc, 0xffd9c2, 0xfff4ea, 0xe0bfcb, 0x46405e], [0x7fa3b4, 0xb7cdd2, 0xeaf0ea, 0xffffff, 0xd3e0de, 0x2f4d4c],
  ],
};
const rgb = (hex) => [(hex >> 16) / 255, ((hex >> 8) & 255) / 255, (hex & 255) / 255];

// scene.rs's random numbers, 64 bits wide.
const wrap = (x) => BigInt.asUintN(64, x);
function hash(x) {
  x = wrap((x ^ (x >> 30n)) * 0xbf58476d1ce4e5b9n);
  x = wrap((x ^ (x >> 27n)) * 0x94d049bb133111ebn);
  return x ^ (x >> 31n);
}
/** chances(seed)(n): 0 to 1, the same for the same numbers. */
function chances(seed) {
  const base = wrap(seed * 0x9e3779b97f4a7c15n), known = new Map();
  return (n) => {
    let c = known.get(n);
    if (c === undefined) known.set(n, (c = Number(hash(wrap(base ^ wrap(BigInt(n)))) >> 40n) / 16777216));
    return c;
  };
}
const smooth = (t) => t * t * (3 - 2 * t);

/** For each layer and column: where the treetops are, and where the ground is. */
function edges(seed, into) {
  for (let i = 0; i < LAYERS; i++) {
    const near = i / (LAYERS - 1), own = wrap(seed + BigInt(1000 * (i + 1)));
    const base = H * (0.52 + 0.44 * near ** 1.15), swing = H * (0.3 - 0.17 * near), across = 2.2 + 2.6 * near;
    const tall = TALL[i], step = tall * 0.3;
    const octaves = [...Array(7).keys()].map((o) => chances(own + BigInt(o))), where = chances(own + 77n), high = chances(own + 78n);
    for (let c = 0; c < COLUMNS; c++) {
      const x = c - EDGE, at = (x / W) * across + 9;
      let sum = 0, size = 1, scale = 1, all = 0;
      for (let o = 0; o < 7; o++) {
        const p = at * scale, l = Math.floor(p), t = smooth(p - l);
        let n = octaves[o](l) * (1 - t) + octaves[o](l + 1) * t;
        if (o < 4) n = 1 - Math.abs(2 * n - 1);
        sum += n * size; all += size; size *= 0.47; scale *= 2.07;
      }
      const y = base - swing * (sum / all - 0.45);
      let top = 0;
      if (tall) {
        const cell = Math.floor(x / step);
        for (let n = cell - 2; n <= cell + 2; n++) {
          const height = tall * (0.45 + 0.55 * high(n)), off = Math.abs(x - (n + 0.2 + 0.6 * where(n)) * step) / (height * 0.21);
          top = Math.max(top, height * (1 - off - 0.1 * (((off * 5) % 1) - 0.5)));
        }
      }
      into.set([y - top, y], (i * COLUMNS + c) * 2);
    }
  }
}

const CLOUDS = [64, 124], STARS = [99, 35], CELL = 26;
function clouds(seed) {
  const data = new Float32Array(CLOUDS[0] * CLOUDS[1] * 4);
  for (let o = 0; o < 4; o++) {
    const c = chances(seed + BigInt(20 + o)), wide = 8 << o, rows = Math.min(CLOUDS[1], (15 << o) + 2);
    for (let j = 0; j < rows; j++) for (let i = 0; i < wide; i++) data[(j * CLOUDS[0] + i) * 4 + o] = c((i * 7919) ^ (j * 104729));
  }
  return data;
}
function stars(seed) {
  const data = new Float32Array(STARS[0] * STARS[1] * 4), [there, x, y, bright] = [5n, 6n, 7n, 8n].map((n) => chances(seed + n));
  for (let j = 0; j < STARS[1]; j++) for (let i = 0; i < STARS[0]; i++) {
    const n = i * 4099 + j;
    if (there(n) > 0.8) data.set([(i + 0.2 + 0.6 * x(n)) * CELL, (j + 0.2 + 0.6 * y(n)) * CELL, bright(n) ** 3, 1 + ((n * 0.618) % 1)], (j * STARS[0] + i) * 4);
  }
  return data;
}

const seedOf = (number, dark) => hash(wrap(BigInt(number) + 0x5ce7en) ^ (dark ? 0n : 0xb1n));
/** Where the sun or the moon of a view stands, in the view's 2560 x 1440. */
function sunOf(number, dark) {
  const c = chances(seedOf(number, dark));
  return [W * (0.18 + 0.64 * c(1)), H * (0.2 + 0.2 * c(2))];
}

function compose(number, dark) {
  const lights = dark ? LIGHTS.dark : LIGHTS.light, seed = seedOf(number, dark);
  const e = new Float32Array(COLUMNS * LAYERS * 2);
  edges(seed, e);
  return {
    colors: lights[number % lights.length].flatMap(rgb), sun: sunOf(number, dark), round: H * (dark ? 0.026 : 0.034),
    night: dark ? 1 : 0, edges: e, clouds: clouds(seed), stars: stars(seed),
  };
}

// It takes a tenth of a second or more, so this file is also the worker that does it.
if (typeof document === "undefined") onmessage = ({ data: [number, dark] }) => {
  const view = compose(number, dark);
  postMessage(view, [view.edges.buffer, view.clouds.buffer, view.stars.buffer]);
};

const VERTEX = `#version 300 es
void main() { gl_Position = vec4(gl_VertexID == 1 ? 3. : -1., gl_VertexID == 2 ? 3. : -1., 0., 1.); }`;

const FRAGMENT = `#version 300 es
precision highp float; precision highp sampler2D;
uniform vec4 view;                    // scene = pixel * view.z + view.xy
uniform float height, time, life, blend, scroll, lean, roundness, night, bent;
uniform vec2 sun; uniform vec3 colors[6]; uniform vec4 meteor; uniform vec4 birds;
uniform sampler2D edgeT, cloudA, cloudB, starT, bendT;
out vec4 result;
const vec2 S = vec2(${W}., ${H}.);
const float TALL[${LAYERS}] = float[](${TALL.map((t) => t.toFixed(2))});
float rand(float n) { return fract(sin(n * 91.7) * 47453.5); }
float wave(float x) { float i = floor(x), t = smoothstep(0., 1., x - i); return mix(rand(i), rand(i + 1.), t); }
vec2 edge(int i, float x) {               // treetops, ground
  float u = clamp(x + ${EDGE}., 0., ${COLUMNS - 2}.); int a = int(u); float t = fract(u);
  vec2 e = mix(texelFetch(edgeT, ivec2(a, i), 0).rg, texelFetch(edgeT, ivec2(a + 1, i), 0).rg, t);
  if (blend > 0.) e = mix(e, mix(texelFetch(edgeT, ivec2(a, i + ${LAYERS}), 0).rg, texelFetch(edgeT, ivec2(a + 1, i + ${LAYERS}), 0).rg, t), blend);
  return e;
}
float bend(int i, float x) {
  float u = clamp(x / S.x, 0., .9999) * ${SPRINGS - 1}.; int a = int(u);
  return mix(texelFetch(bendT, ivec2(a, i - ${WOODS}), 0).r, texelFetch(bendT, ivec2(a + 1, i - ${WOODS}), 0).r, fract(u));
}
float cloud(sampler2D of, vec2 p) {
  float sum = 0.;
  for (int o = 0; o < 4; o++) {
    float s = float(1 << o); int wide = 8 << o;
    vec2 q = vec2((p.x / S.x * 3.2 + time * .03 * (1. + .22 * float(o))) * s + 3., max(p.y, 0.) / S.y * 15. * s), i = floor(q), t = smoothstep(0., 1., q - i);
    int x = int(i.x) % wide, x1 = (x + 1) % wide, y = int(i.y);
    sum += mix(mix(texelFetch(of, ivec2(x, y), 0)[o], texelFetch(of, ivec2(x1, y), 0)[o], t.x), mix(texelFetch(of, ivec2(x, y + 1), 0)[o], texelFetch(of, ivec2(x1, y + 1), 0)[o], t.x), t.y) * .5 / s;
  }
  return smoothstep(0., 1., (sum - .5) * 4.2);
}
void main() {
  vec2 p = vec2(gl_FragCoord.x, height - gl_FragCoord.y) * view.z + view.xy; float px = view.z;
  float down = p.y / (S.y * .66);
  vec3 color = down < .5 ? mix(colors[0], colors[1], smoothstep(0., 1., down * 2.)) : mix(colors[1], colors[2], smoothstep(0., 1., down * 2. - 1.));
  vec2 far = p - vec2(lean * 4., 0.); float away = distance(far, sun + vec2(0., scroll * .62));
  float glow = 1. + life * .07 * sin(time * .5);
  color = mix(color, colors[3], (.34 * exp(-away / (S.y * .30)) + .40 * exp(-away / (S.y * .060))) * glow);
  if (night > 0. && far.y < S.y * .62 && far.y > 0.) {
    vec4 s = texelFetch(starT, ivec2(clamp(far / ${CELL}., vec2(0.), vec2(${STARS[0] - 1}., ${STARS[1] - 1}.))), 0);
    if (s.a > 0.) {
      float near = distance(far, s.xy) / max(.75 + .9 * s.z, px * .7);
      float twinkle = 1. + life * .6 * sin(time * (1.2 + 2.6 * fract(s.a * 7.)) + s.a * 80.);
      color = mix(color, vec3(1.), max(1. - near, 0.) * (.35 + .65 * s.z) * (1. - far.y / (S.y * .62)) * night * twinkle);
    }
  }
  float veil = blend <= 0. ? cloud(cloudA, far) : mix(cloud(cloudA, far), cloud(cloudB, far), blend);
  color = mix(color, mix(colors[2], colors[3], .45), veil * (.16 + .16 * min(down, 1.)));
  if (meteor.w > 0.) {
    vec2 dir = vec2(cos(meteor.z), sin(meteor.z)), q = far - (meteor.xy + dir * meteor.w * 900.); float back = -dot(q, dir), side = abs(dot(q, vec2(-dir.y, dir.x)));
    float tail = 340. * sin(meteor.w * 3.1416);
    if (back > -3. && back < tail) color = mix(color, vec3(1.), exp(-side * side / (2.2 + px)) * pow(1. - max(back, 0.) / tail, 2.) * sin(meteor.w * 3.1416) * .9);
  }
  color = mix(color, colors[3], clamp((roundness - away) / max(1.6, px) + .5, 0., 1.) * .97);
  if (birds.w > 0.) for (int i = 0; i < 6; i++) {
    float f = float(i), size = birds.z * (.75 + .5 * rand(f + 3.));
    vec2 q = (far - birds.xy - vec2(-(abs(f - 2.) * 58. + 20. * rand(f)), (f - 2.) * 26. + 14. * rand(f + 9.) + 6. * sin(time * .9 + f))) / size;
    if (abs(q.x) < 1. && abs(q.y) < 1.) {
      float x = abs(q.x), flap = sin(time * (6.5 + rand(f)) + f * 1.7) * .55 + .1, y = -flap * (1.5 * x - 1.1 * x * x) ;
      color = mix(color, mix(colors[4], colors[5], .8), (1. - smoothstep(.07 * (1.15 - x), .07 * (1.15 - x) + px * 1.4 / size, abs(q.y - y))) * birds.w);
    }
  }
  for (int i = 0; i < ${LAYERS}; i++) {
    float near = float(i) / ${LAYERS - 1}.;
    vec2 q = p - vec2(lean * (4. + 26. * near), scroll * .46 * (1. - near));
    vec2 at = q;
    if (bent > 0. && i >= ${WOODS}) {
      // Feet stay, tops go furthest, and a little down. What is here now stood where the bend is undone.
      float up = clamp((edge(i, q.x).y - q.y) / TALL[i], 0., 1.3), arm = pow(up, 1.35) * TALL[i];
      if (up > 0.) { float b = bend(i, q.x); b = bend(i, q.x - b * arm); at -= vec2(b, .35 * b * b) * arm; }
    }
    float depth = at.y - edge(i, at.x).x;
    if (depth <= -.5 * max(px, 1.)) continue;
    float foot = smoothstep(0., 1., depth / (S.y * .24)), mist = .62 * (1. - near) + .08;
    mist *= 1. + life * .5 * (wave(q.x / S.x * 3.4 - time * .045 * (1. + near) + near * 31.) - .5) * (1. - near);
    vec3 here = mix(mix(colors[4], colors[5], .10 + .90 * pow(near, .85)), colors[4], foot * mist);
    here = mix(here, colors[3], .10 * exp(-max(depth, 0.) / (S.y * .022)) * exp(-abs(q.x - sun.x) / (S.x * .35)));
    color = mix(color, here, clamp(depth / max(px, 1.) + .5, 0., 1.));
  }
  result = vec4(color + (fract(sin(dot(gl_FragCoord.xy, vec2(12.9898, 78.233))) * 43758.5453) - .5) / 255., 1.);
}`;

function landscape(canvas) {
  const gl = canvas.getContext("webgl2", { alpha: false, antialias: false, depth: false, powerPreference: "low-power", failIfMajorPerformanceCaveat: true });
  if (!gl) return null;
  const program = gl.createProgram();
  for (const [type, source] of [[gl.VERTEX_SHADER, VERTEX], [gl.FRAGMENT_SHADER, FRAGMENT]]) {
    const shader = gl.createShader(type);
    gl.shaderSource(shader, source); gl.compileShader(shader); gl.attachShader(program, shader);
  }
  gl.linkProgram(program);
  if (!gl.getProgramParameter(program, gl.LINK_STATUS)) { console.warn(gl.getProgramInfoLog(program)); return null; }
  gl.useProgram(program);
  gl.bindVertexArray(gl.createVertexArray());
  const at = new Proxy({}, { get: (known, name) => (known[name] ??= gl.getUniformLocation(program, name)) });

  const textures = ["edgeT", "cloudA", "cloudB", "starT", "bendT"].map((name, unit) => {
    const texture = gl.createTexture();
    gl.activeTexture(gl.TEXTURE0 + unit); gl.bindTexture(gl.TEXTURE_2D, texture);
    for (const p of [gl.TEXTURE_MIN_FILTER, gl.TEXTURE_MAG_FILTER]) gl.texParameteri(gl.TEXTURE_2D, p, gl.NEAREST);
    gl.uniform1i(at[name], unit);
    return texture;
  });
  gl.activeTexture(gl.TEXTURE0);
  gl.texStorage2D(gl.TEXTURE_2D, 1, gl.RG32F, COLUMNS, 2 * LAYERS);
  const setEdges = (row, data) => { gl.activeTexture(gl.TEXTURE0); gl.texSubImage2D(gl.TEXTURE_2D, 0, 0, row, COLUMNS, LAYERS, gl.RG, gl.FLOAT, data); };
  const setMap = (unit, [w, h], data) => { gl.activeTexture(gl.TEXTURE0 + unit); gl.texImage2D(gl.TEXTURE_2D, 0, gl.RGBA32F, w, h, 0, gl.RGBA, gl.FLOAT, data); };

  gl.activeTexture(gl.TEXTURE4); gl.texStorage2D(gl.TEXTURE_2D, 1, gl.R32F, SPRINGS, LAYERS - WOODS);

  // Views come back in the order they were asked for; only the last one asked for counts.
  const worker = new Worker("landscape.js"), asked = [];
  worker.onmessage = ({ data }) => { const then = asked.shift(); if (!asked.length) then(data); };
  const ask = (number, dark, then) => { asked.push(then); worker.postMessage([number, dark]); };

  let now, next = null, blend = 0;                       // the view, and the one it turns into
  let time = 0, life = 0, scroll = 0, lean = 0, leaning = 0, last = 0, frame = 0, visible = true, paused = false, moved = true, swaying = false;
  const bends = new Float32Array(SPRINGS * (LAYERS - WOODS)), speeds = new Float32Array(bends.length);
  let pointer = null, before = null, bent = false, place = [0, 0, 1, 0, 0];
  let meteor = null, birds = null, wait = 6, onturn = null, quality = 1, slow = 0;

  function size() {
    const box = canvas.getBoundingClientRect(), dense = Math.min(devicePixelRatio, 1.5, Math.sqrt(2.6e6 / (box.width * box.height))) * quality;
    canvas.width = Math.round(box.width * dense); canvas.height = Math.round(box.height * dense);
    gl.viewport(0, 0, canvas.width, canvas.height);
    // Like the picture's `background: center bottom / cover`.
    const scale = Math.min(W / canvas.width, H / canvas.height);
    gl.uniform4f(at.view, (W - canvas.width * scale) / 2, H - canvas.height * scale, scale, 0);
    place = [(W - canvas.width * scale) / 2, H - canvas.height * scale, scale * canvas.width / box.width, box.left + scrollX, box.top + scrollY];
    gl.uniform1f(at.height, canvas.height);
    moved = true;
  }

  function draw() {
    const mix = (a, b) => (next ? a + (b - a) * blend : a), to = next ?? now;
    gl.uniform3fv(at["colors[0]"], now.colors.map((c, i) => mix(c, to.colors[i])));
    // On its way from one place to the other it is behind the mountains.
    gl.uniform2f(at.sun, mix(now.sun[0], to.sun[0]), mix(now.sun[1], to.sun[1]) + (next ? Math.sin(blend * Math.PI) * H * 0.42 : 0));
    gl.uniform1f(at.roundness, mix(now.round, to.round));
    gl.uniform1f(at.night, next ? (blend < 0.5 ? now.night * (1 - 2 * blend) : to.night * (2 * blend - 1)) : now.night);
    for (const [name, value] of Object.entries({ time, life, scroll, lean, blend: next ? blend : 0, bent: +bent })) gl.uniform1f(at[name], value);
    gl.uniform4f(at.meteor, ...(meteor ? [meteor.x, meteor.y, meteor.angle, meteor.t] : [0, 0, 0, 0]));
    gl.uniform4f(at.birds, ...(birds ? [birds.x, birds.y, birds.size, 1] : [0, 0, 1, 0]));
    gl.drawArrays(gl.TRIANGLES, 0, 3);
  }

  // The trees: a row of springs for each layer that has some. The pointer parts them, and takes them along where it goes;
  // left alone they swing back, the big ones slowly. True while any of them moves.
  function sway(passed) {
    const here = pointer && [(pointer[0] + scrollX - place[3]) * place[2] + place[0], (pointer[1] + scrollY - place[4]) * place[2] + place[1]];
    const from = before ?? here, steps = Math.ceil(passed * 120), dt = passed / steps;
    const wind = here && passed ? Math.max(-1, Math.min(1, (here[0] - from[0]) / passed / 1600)) : 0;
    let moving = false, any = false;
    for (let layer = WOODS; layer < LAYERS; layer++) {
      const near = layer / (LAYERS - 1), reach = 46 + TALL[layer] * 0.9, dx = lean * (4 + 26 * near), dy = scroll * 0.46 * (1 - near);
      const pull = (2 * Math.PI * (3.1 - 1.5 * near ** 3)) ** 2, drag = 0.36 * Math.sqrt(pull);
      for (let n = 0; n < SPRINGS; n++) {
        const k = (layer - WOODS) * SPRINGS + n, x = (n / (SPRINGS - 1)) * W;
        let wish = 0;
        if (here) {
          // The nearest point of the way the pointer has come since the last picture.
          const way = here[0] - from[0], t = way ? Math.max(0, Math.min(1, (x + dx - from[0]) / way)) : 1;
          const off = (x + dx - from[0] - way * t) / reach;
          if (Math.abs(off) < 2.5) {
            const ground = now.edges[(layer * COLUMNS + Math.round(x) + EDGE) * 2 + 1], y = from[1] + (here[1] - from[1]) * t - dy;
            const over = (y - ground + TALL[layer] * 0.5) / (TALL[layer] * 0.8 + 22);
            wish = Math.exp(-off * off - over * over) * (off * 0.5 + wind * 0.42);
          }
        }
        if (!wish && !bends[k] && !speeds[k]) continue;
        for (let i = 0; i < steps; i++) { speeds[k] += (pull * (wish - bends[k]) - drag * speeds[k]) * dt; bends[k] += speeds[k] * dt; }
        bends[k] = Math.max(-0.5, Math.min(0.5, bends[k]));
        if (Math.abs(wish - bends[k]) < 0.002 && Math.abs(speeds[k]) < 0.01) { bends[k] = Math.abs(wish) < 0.002 ? 0 : wish; speeds[k] = 0; } else moving = true;
        any ||= bends[k] !== 0;
      }
    }
    before = here; bent = any;
    if (any || moving) { gl.activeTexture(gl.TEXTURE4); gl.texSubImage2D(gl.TEXTURE_2D, 0, 0, 0, SPRINGS, LAYERS - WOODS, gl.RED, gl.FLOAT, bends); }
    return moving;
  }

  function visit() {                                    // a meteor, or birds
    if (next || !now) return;
    if (now.night) meteor ??= { x: W * (0.15 + 0.6 * Math.random()), y: H * (0.04 + 0.16 * Math.random()), angle: 0.25 + 0.3 * Math.random(), t: 0.001 };
    else birds ??= { x: W * 0.12, y: H * (0.16 + 0.14 * Math.random()), size: 17 + 8 * Math.random() };
  }

  function step(stamp) {
    frame = 0;
    if (!now || !visible || document.hidden) return;
    const passed = Math.min((stamp - last) / 1000, 0.1), busy = moved || swaying || next || meteor || Math.abs(leaning - lean) > 0.002;
    // The clouds are slow: 30 pictures a second are enough for them. Everything else gets all there are.
    if (busy || passed >= 0.031) {
      last = stamp; moved = false;
      // Too much for this graphics card: fewer pixels, and in the end the picture.
      slow = passed > 0.055 ? slow + 1 : Math.max(0, slow - 0.5);
      if (slow > 20) { slow = 0; quality *= 0.7; if (quality < 0.4) return stop(); size(); }
      lean += (leaning - lean) * Math.min(1, passed * 5);
      swaying = sway(passed);
      if (!paused) {
        time += passed; life = Math.min(1, life + passed / 3);
        if ((wait -= passed) < 0) { wait = 11 + 12 * Math.random(); visit(); }
        if (meteor && (meteor.t += passed / 0.95) >= 1) meteor = null;
        if (birds && (birds.x += passed * 95) > W * 1.15) birds = null;
      }
      if (next) {
        next.t = Math.min(1, next.t + passed / 1.9); blend = next.t < 0.5 ? 4 * next.t ** 3 : 1 - (2 - 2 * next.t) ** 3 / 2;
        onturn?.(blend);
        if (next.t === 1) settle();
      }
      draw();
    }
    if (!paused || busy) wake();
  }
  function wake() { if (!frame && visible) frame = requestAnimationFrame(step); }
  function stop() { visible = false; watch.disconnect(); canvas.classList.remove("on"); }
  function settle() {
    if (!next) return;
    onturn?.(1); onturn = null; now = next; next = null; blend = 0;
    setEdges(0, now.edges); setMap(1, CLOUDS, now.clouds);
  }

  const watch = new IntersectionObserver(([e]) => { visible = e.isIntersecting; last = performance.now(); wake(); });
  watch.observe(canvas);
  document.addEventListener("visibilitychange", () => { last = performance.now(); wake(); });
  new ResizeObserver(() => { size(); if (now) draw(); }).observe(canvas);
  addEventListener("scroll", () => { scroll = Math.max(0, scrollY) * (W / canvas.clientWidth) * 0.55; moved = true; wake(); }, { passive: true });
  if (matchMedia("(hover: hover)").matches) {
    addEventListener("pointermove", (e) => { leaning = (e.clientX / innerWidth - 0.5) * -2; pointer = [e.clientX, e.clientY]; moved = true; wake(); }, { passive: true });
    document.documentElement.addEventListener("pointerleave", () => { pointer = null; moved = true; wake(); });
  }
  canvas.addEventListener("webglcontextlost", stop);

  return {
    show(number, dark) {
      ask(number, dark, (view) => {
        settle(); now = view; setEdges(0, now.edges); setMap(1, CLOUDS, now.clouds); setMap(3, STARS, now.stars);
        size(); last = performance.now(); draw(); wake(); if (visible) canvas.classList.add("on");
      });
    },
    /** Turns into another view; `told(0 to 1)` hears how far it is. */
    turn(number, dark, told) {
      ask(number, dark, (view) => {
        settle(); next = view; next.t = blend = 0; birds = meteor = null;
        setEdges(LAYERS, next.edges); setMap(2, CLOUDS, next.clouds);
        let swapped = false;
        onturn = (b) => { if (b >= 0.5 && !swapped) { swapped = true; setMap(3, STARS, view.stars); } told(b); };
        last = performance.now(); wake();
      });
    },
    visit() { visit(); wake(); },
    get paused() { return paused; },
    set paused(p) { paused = p; last = performance.now(); wake(); },
  };
}
