/**
 * The moving picture behind the page: colours that flow like liquid, and Glyphs' own cursor in glass.
 *
 * Two canvases. The far one holds only the colours, small, because they are soft anyway. The near one holds
 * the glass, which looks through itself at the same colours and at the headline under it, and bends both.
 * Everything eases towards where it should be, by time and not by frame, so it moves the same on every screen.
 */
'use strict';

/**
 * Does this page move? The computer's own setting decides, until the visitor presses the switch.
 */
window.motion = (() => {
  const asks = matchMedia('(prefers-reduced-motion: reduce)'), root = document.documentElement, told = [];
  let choice = '';
  try { choice = localStorage.getItem('motion') ?? ''; } catch { /* private window */ }
  const still = () => (choice ? choice === 'off' : asks.matches);
  const apply = () => { root.classList.toggle('still', still()); root.classList.toggle('lively', !still()); for (const f of told) f(); };
  asks.addEventListener('change', apply);
  apply();
  return {
    get still() { return still(); },
    get asked() { return asks.matches; },
    set(on) { choice = on ? 'on' : 'off'; try { localStorage.setItem('motion', choice); } catch { /* private window */ } apply(); },
    on: (f) => told.push(f),
  };
})();

window.glass = (() => {
  const SHARED = `#version 300 es
precision highp float;
uniform vec2 uSize; uniform float uTime, uScroll, uRipple, uDim; uniform vec4 uMouse; uniform vec3 uInk, uMate;

// Sheets of colour that fold over each other: dark, then the accent, then light at the crest.
vec3 liquid(vec2 at) {
  vec2 p = (at - 0.5) * vec2(uSize.x / uSize.y, 1.0);
  vec2 m = (uMouse.xy - 0.5) * vec2(uSize.x / uSize.y, 1.0);
  vec2 away = p - m;
  p += away * exp(-dot(away, away) * 7.0) * (0.22 + uMouse.z * 0.5);
  p.y += uRipple * 0.045 * sin(p.x * 15.0 - uTime * 7.0) * exp(-p.y * p.y * 5.0);
  p = p * 1.05 + vec2(0.35, uScroll * 0.32);
  float t = uTime * 0.12;
  for (float i = 1.0; i < 4.5; i++) {
    p.x += 0.62 / i * cos(i * 1.55 * p.y + t * 1.7 + i * 1.3);
    p.y += 0.50 / i * cos(i * 1.35 * p.x - t * 1.3 + i * 2.1);
  }
  float v = 0.5 + 0.5 * sin(1.5 * p.x + 0.9 * p.y);
  float w = 0.5 + 0.5 * cos(1.15 * p.y - 0.7 * p.x + 1.0);
  vec3 night = vec3(0.020, 0.016, 0.042);
  vec3 body = mix(uInk, uMate, 0.85 * smoothstep(0.62, 1.04, w));
  float lit = smoothstep(0.0, 0.62, w);
  vec3 c = mix(night, body * 0.24, smoothstep(0.22, 0.60, v));
  c = mix(c, body * (0.5 + 0.5 * lit), smoothstep(0.56, 0.86, v));
  // The light on the crest goes first when it gets dark, or it would turn grey.
  c = mix(c, mix(body, vec3(1.0), 0.70), smoothstep(0.966, 1.0, v) * lit * lit * pow(uDim, 4.0));
  return mix(night, c, uDim);
}
float grain(vec2 p) { return fract(sin(dot(p, vec2(12.9898, 78.233))) * 43758.5453) - 0.5; }
`;

  const FAR = `${SHARED}
in vec2 vAt; out vec4 oColour;
void main() { oColour = vec4(liquid(vAt) + grain(gl_FragCoord.xy + uTime) / 160.0, 1.0); }`;

  const NEAR = `${SHARED}
in vec2 vAt; out vec4 oColour;
uniform mat3 uTurn; uniform vec2 uPlace; uniform float uRadius, uFade; uniform vec4 uWords; uniform float uHasWords; uniform sampler2D uText;

const float BOUND = 1.02, EDGE = 0.075, IOR = 1.38;
const vec2 POLY[4] = vec2[4](vec2(-0.574, 0.574), vec2(0.840, 0.051), vec2(0.238, -0.238), vec2(-0.051, -0.840));

// The outline of the app's icon, in glass: thick along the fold, thinner to the wings, all edges rounded.
float outline(vec2 p) {
  float d = dot(p - POLY[0], p - POLY[0]), s = 1.0;
  for (int i = 0, j = 3; i < 4; j = i, i++) {
    vec2 e = POLY[j] - POLY[i], w = p - POLY[i];
    vec2 b = w - e * clamp(dot(w, e) / dot(e, e), 0.0, 1.0);
    d = min(d, dot(b, b));
    bvec3 c = bvec3(p.y >= POLY[i].y, p.y < POLY[j].y, e.x * w.y > e.y * w.x);
    if (all(c) || all(not(c))) s = -s;
  }
  return s * sqrt(d);
}
float field(vec3 p) {
  float side = outline(p.xy) - 0.105 + EDGE;
  float fold = sqrt(dot(p.xy, vec2(0.7071)) * dot(p.xy, vec2(0.7071)) + 0.0006);
  float flat_ = (abs(p.z) - 0.185 + fold * 0.135) * 0.99 + EDGE;
  vec2 q = vec2(side, flat_);
  return min(max(q.x, q.y), 0.0) + length(max(q, 0.0)) - EDGE;
}
vec3 normal(vec3 p) {
  const vec2 e = vec2(1.0, -1.0) * 0.0012;
  return normalize(e.xyy * field(p + e.xyy) + e.yyx * field(p + e.yyx) + e.yxy * field(p + e.yxy) + e.xxx * field(p + e.xxx));
}
// What stands behind the glass, at a place on the page.
vec3 behind(vec2 at, vec2 dx, vec2 dy) {
  vec3 c = liquid(at);
  if (uHasWords > 0.0) {
    vec2 w = (vec2(at.x, 1.0 - at.y) * uSize - uWords.xy) / uWords.zw;
    vec2 in_ = step(vec2(0.0), w) * step(w, vec2(1.0));
    c = mix(c, vec3(0.97, 0.965, 1.0), textureGrad(uText, w, dx, dy).a * in_.x * in_.y);
  }
  return c;
}
// A dark studio with a long lamp above, a softer one to the side, and the accent from below.
vec3 studio(vec3 d) {
  float top = smoothstep(0.55, 0.80, d.y) * smoothstep(0.75, 0.30, abs(d.x + 0.15));
  float side = smoothstep(0.62, 0.84, -d.x) * smoothstep(0.6, 0.1, abs(d.y - 0.12));
  float low = smoothstep(0.35, 0.95, -d.y);
  return vec3(1.0) * top * 1.5 + mix(vec3(1.0), uMate, 0.5) * side * 0.85 + uInk * low * 0.55 + 0.02;
}
// The page is a wall some way behind the glass.
vec2 wall(vec3 from, vec3 d) { return (uPlace + (from.xy + d.xy / max(-d.z, 0.28) * (0.62 + from.z)) * uRadius) / uSize; }
void main() {
  vec2 q = (vAt * uSize - uPlace) / uRadius;
  if (dot(q, q) > BOUND * BOUND) discard;
  // Turn the ray into the glass's own space. A little perspective gives it weight.
  vec3 eye = vec3(q * 0.16, 5.0), ray = normalize(vec3(q, 0.0) - eye);
  vec3 o = uTurn * vec3(q, 0.0), d = uTurn * ray;
  o -= d * 1.1;
  float pixel = 1.3 / uRadius, t = 0.0, near = 1e3, atNear = 0.0, h = 1.0;
  for (int i = 0; i < 46; i++) {
    h = field(o + d * t);
    if (h < near) { near = h; atNear = t; }
    if (h < 0.0008 || t > 2.3) break;
    t += h;
  }
  float cover = 1.0;
  if (h >= 0.0008) { cover = 1.0 - clamp(near / pixel, 0.0, 1.0); t = atNear; if (cover <= 0.0) discard; }

  mat3 back = transpose(uTurn);
  vec3 p = o + d * t, n = normal(p);
  float facing = clamp(-dot(n, d), 0.0, 1.0);
  float shine = 0.04 + 0.96 * pow(1.0 - facing, 5.0);
  vec3 bounce_ = back * reflect(d, n);
  // At the very edge glass mirrors what is just beside it, so the outline melts into the colours.
  vec3 mirror = mix(studio(bounce_), liquid((uPlace + (q + bounce_.xy * 0.5) * uRadius) / uSize) * 1.15 + 0.05, smoothstep(0.1, -0.7, bounce_.z));

  // Into the glass, to the far side, and out again, each colour bent a little differently.
  vec3 r = refract(d, n, 1.0 / IOR), s = p - n * 0.012;
  float inside = 0.0;
  vec3 m = n;
  for (int bounce = 0; bounce < 2; bounce++) {
    float u = 0.0;
    for (int i = 0; i < 22; i++) { float k = -field(s + r * u); if (k < 0.0009 && i > 0) break; u += max(k, 0.004); }
    s += r * u; inside += u;
    m = -normal(s);
    vec3 leaves = refract(r, m, IOR);
    if (bounce == 1 || dot(leaves, leaves) > 0.0) break;
    r = reflect(r, m); s += m * 0.012;
  }
  vec3 seen, exit = back * s;
  // Light that is trapped inside takes on the colours right behind it. Anything darker looks like a crack.
  vec3 trapped = max(liquid((uPlace + exit.xy * uRadius) / uSize), mix(uInk, uMate, 0.5 + 0.5 * n.y) * 0.4) * 0.85;
  // How fast the view changes from point to point: where it races, the words are read from a smaller copy.
  vec3 mid = refract(r, m, IOR);
  if (dot(mid, mid) < 0.5) mid = reflect(r, m);
  vec2 spot = wall(exit, back * mid) * uSize, dx = clamp(dFdx(spot), -90.0, 90.0) / uWords.zw, dy = clamp(dFdy(spot), -90.0, 90.0) / uWords.zw;
  for (int c = 0; c < 3; c++) {
    vec3 out_ = refract(r, m, IOR + (float(c) - 1.0) * 0.045);
    if (dot(out_, out_) < 0.5) out_ = reflect(r, m);
    out_ = back * out_;
    vec3 room = trapped + studio(out_) * 0.35;
    seen[c] = mix(room, behind(wall(exit, out_), dx, dy), smoothstep(-0.02, -0.34, out_.z))[c];
  }
  vec3 tint = mix(vec3(1.0), mix(uInk, uMate, 0.55 + 0.45 * sign(p.x + p.y)), 0.55);
  vec3 c = seen * mix(vec3(1.0), tint, 1.0 - exp(-inside * 1.5));
  // Light caught inside, so it stays visible over the dark.
  c += mix(uInk, uMate, 0.5 + 0.5 * n.y) * (0.05 + 0.20 * pow(1.0 - facing, 2.0));
  c = mix(c, mirror, shine) + mirror * 0.13;
  // The bevel catches the lamp.
  c += vec3(1.0) * pow(clamp(dot(back * n, normalize(vec3(-0.45, 0.75, 0.55))), 0.0, 1.0), 26.0) * 0.55;
  c = min(c, vec3(1.0)) + grain(gl_FragCoord.xy) / 200.0;
  float a = cover * uFade;
  oColour = vec4(c * a, a);
}`;

  const CORNERS = `#version 300 es
in vec2 aAt; out vec2 vAt; void main() { vAt = aAt * 0.5 + 0.5; gl_Position = vec4(aAt, 0.0, 1.0); }`;

  const mix = (a, b, k) => a + (b - a) * k;
  const rgb = (hex) => [1, 3, 5].map((i) => parseInt(hex.slice(i, i + 2), 16) / 255);

  /** The colour that flows beside the accent: a step round the wheel, towards blue where it can. */
  const mate = ([r, g, b]) => {
    const hi = Math.max(r, g, b), lo = Math.min(r, g, b), d = hi - lo || 1e-6;
    const h = (hi === r ? ((g - b) / d + 6) % 6 : hi === g ? (b - r) / d + 2 : (r - g) / d + 4) * 60;
    const turn = h > 215 && h < 345 ? -48 : h > 160 ? 34 : h > 75 ? 48 : -26;
    const H = (h + turn + 360) % 360, s = Math.min(1, d / (1 - Math.abs(hi + lo - 1) + 1e-6)), l = Math.min(0.62, Math.max(0.5, (hi + lo) / 2 + 0.03));
    const f = (n) => { const k = (n + H / 30) % 12; return l - s * Math.min(l, 1 - l) * Math.max(-1, Math.min(k - 3, 9 - k, 1)); };
    return [f(0), f(8), f(4)];
  };

  const program = (canvas, code, alpha) => {
    const gl = canvas.getContext('webgl2', { alpha, antialias: false, depth: false, stencil: false, premultipliedAlpha: true, powerPreference: 'high-performance' });
    if (!gl) return null;
    const p = gl.createProgram();
    for (const [kind, text] of [[gl.VERTEX_SHADER, CORNERS], [gl.FRAGMENT_SHADER, code]]) {
      const s = gl.createShader(kind);
      gl.shaderSource(s, text);
      gl.compileShader(s);
      gl.attachShader(p, s);
    }
    gl.linkProgram(p);
    const aside = gl.getExtension('KHR_parallel_shader_compile'), places = {};
    let state = 0; // 1: ready, -1: it cannot be made
    /** The graphics card prepares the picture in the background; asking for the result too early would hold up the page. */
    const ready = (now = false) => {
      if (state || (!now && aside && !gl.getProgramParameter(p, aside.COMPLETION_STATUS_KHR))) return state;
      if (!gl.getProgramParameter(p, gl.LINK_STATUS)) {
        if (!gl.isContextLost()) console.warn('The glass could not be made.', ...gl.getAttachedShaders(p).map((s) => gl.getShaderInfoLog(s)));
        return (state = -1);
      }
      gl.useProgram(p);
      gl.bindBuffer(gl.ARRAY_BUFFER, gl.createBuffer());
      gl.bufferData(gl.ARRAY_BUFFER, new Float32Array([-1, -1, 3, -1, -1, 3]), gl.STATIC_DRAW);
      const at = gl.getAttribLocation(p, 'aAt');
      gl.enableVertexAttribArray(at);
      gl.vertexAttribPointer(at, 2, gl.FLOAT, false, 0, 0);
      return (state = 1);
    };
    return { gl, canvas, ready, u: (name) => (places[name] ??= gl.getUniformLocation(p, name)) };
  };

  /**
   * far, near: the canvases. lens: elements whose words the glass bends.
   * pose(): where the glass should be, in the window: { x, y, size, tilt: [x, y, z], fade, dim }.
   */
  const start = ({ far, near, lens, pose }) => {
    const back = program(far, FAR, false), front = back && program(near, NEAR, true);
    if (!front || back.ready(true) < 0) return null;
    const { gl } = front;
    let w = 0, h = 0, sharp = 1.5, frame = 0, last = 0, clock = 96, lost = false;
    const mouse = { x: 0.62, y: 0.55, tx: 0.62, ty: 0.55, speed: 0, seen: false };
    const now = { x: 0, y: 0, size: 0, a: 0, b: 0, c: 0, fade: 0, dim: 1, scroll: 0, spin: 0, ripple: 0, ink: [0.545, 0.239, 1], mate: [0.2, 0.4, 1] };
    let ink = now.ink, ripple = 0, fresh = true, lastScroll = scrollY, entered = 0;

    // The words under the glass, drawn once per size exactly where the page has them.
    const words = new Map();
    let shown = null;
    const draw = (el) => {
      const box = el.getBoundingClientRect(), style = getComputedStyle(el), k = Math.min(2, devicePixelRatio || 1);
      if (!box.width) return null;
      const c = document.createElement('canvas');
      c.width = Math.ceil(box.width * k); c.height = Math.ceil(box.height * k);
      const g = c.getContext('2d');
      g.scale(k, k);
      g.font = `${style.fontWeight} ${style.fontSize} ${style.fontFamily}`;
      g.letterSpacing = style.letterSpacing;
      g.fillStyle = '#fff';
      g.textBaseline = 'alphabetic';
      const m = g.measureText('H'), range = document.createRange();
      const walk = document.createTreeWalker(el, NodeFilter.SHOW_TEXT);
      for (let node = walk.nextNode(); node; node = walk.nextNode()) {
        for (const word of node.data.matchAll(/\S+/g)) {
          range.setStart(node, word.index); range.setEnd(node, word.index + word[0].length);
          const r = range.getBoundingClientRect();
          // The letters' box is centred on the font's own height, whatever the line height.
          g.fillText(word[0], r.left - box.left, r.top - box.top + (r.height + m.fontBoundingBoxAscent - m.fontBoundingBoxDescent) / 2);
        }
      }
      return c;
    };
    const lay = () => { words.clear(); for (const el of lens) { const c = draw(el); if (c) words.set(el, c); } shown = null; };
    const texture = gl.createTexture();
    gl.bindTexture(gl.TEXTURE_2D, texture);
    for (const [k, v] of [[gl.TEXTURE_MIN_FILTER, gl.LINEAR_MIPMAP_LINEAR], [gl.TEXTURE_MAG_FILTER, gl.LINEAR], [gl.TEXTURE_WRAP_S, gl.CLAMP_TO_EDGE], [gl.TEXTURE_WRAP_T, gl.CLAMP_TO_EDGE]]) gl.texParameteri(gl.TEXTURE_2D, k, v);

    const measure = () => {
      w = innerWidth; h = near.clientHeight || innerHeight;
      far.width = Math.max(64, Math.round(w / 4)); far.height = Math.max(64, Math.round(h / 4));
      near.width = Math.round(w * sharp); near.height = Math.round(h * sharp);
      back.gl.viewport(0, 0, far.width, far.height);
      gl.viewport(0, 0, near.width, near.height);
    };

    const paint = () => {
      for (const { gl: g, u } of entered ? [back, front] : [back]) {
        g.uniform2f(u('uSize'), w, h);
        g.uniform1f(u('uTime'), clock);
        g.uniform1f(u('uScroll'), motion.still ? 0 : now.scroll / h);
        g.uniform1f(u('uRipple'), now.ripple);
        g.uniform1f(u('uDim'), now.dim);
        g.uniform4f(u('uMouse'), mouse.x, 1 - mouse.y, mouse.speed, 0);
        g.uniform3fv(u('uInk'), now.ink);
        g.uniform3fv(u('uMate'), now.mate);
      }
      back.gl.drawArrays(back.gl.TRIANGLES, 0, 3);

      if (!entered) return;
      gl.disable(gl.SCISSOR_TEST);
      gl.clearColor(0, 0, 0, 0);
      gl.clear(gl.COLOR_BUFFER_BIT);
      const r = now.size / 2;
      if (now.fade < 0.004 || r < 3 || now.y < -r * 1.1 || now.y > h + r * 1.1) return;
      // Only the square around the glass is worked out.
      const reach = r * 1.03;
      gl.enable(gl.SCISSOR_TEST);
      gl.scissor(Math.floor((now.x - reach) * sharp), Math.floor((h - now.y - reach) * sharp), Math.ceil(reach * 2 * sharp), Math.ceil(reach * 2 * sharp));
      let el = null, best = r * 1.4;
      for (const e of words.keys()) {
        const b = e.getBoundingClientRect(), gap = Math.max(b.top - now.y, now.y - b.bottom, 0);
        if (gap < best) { best = gap; el = e; }
      }
      if (el) {
        if (el !== shown) { gl.texImage2D(gl.TEXTURE_2D, 0, gl.RGBA, gl.RGBA, gl.UNSIGNED_BYTE, words.get(el)); gl.generateMipmap(gl.TEXTURE_2D); shown = el; }
        const b = el.getBoundingClientRect();
        gl.uniform4f(front.u('uWords'), b.left, b.top, b.width, b.height);
      }
      gl.uniform1f(front.u('uHasWords'), el ? 1 : 0);
      const [sa, ca, sb, cb, sc, cc] = [now.a, now.b, now.c].flatMap((v) => [Math.sin(v), Math.cos(v)]);
      // From the window's space into the glass's own: turn about x, then y, then z.
      gl.uniformMatrix3fv(front.u('uTurn'), false, [
        cb * cc, sa * sb * cc - ca * sc, ca * sb * cc + sa * sc,
        cb * sc, sa * sb * sc + ca * cc, ca * sb * sc - sa * cc,
        -sb, sa * cb, ca * cb,
      ]);
      gl.uniform2f(front.u('uPlace'), now.x, h - now.y);
      gl.uniform1f(front.u('uRadius'), r);
      gl.uniform1f(front.u('uFade'), now.fade);
      gl.drawArrays(gl.TRIANGLES, 0, 3);
    };

    // If the computer cannot keep up, it draws fewer points, and at the very end stands still.
    const pace = []; let calm = false;
    const watch = (ms) => {
      if (ms > 200) return;
      pace.push(ms);
      if (pace.length < 50) return;
      const mid = pace.sort((a, b) => a - b)[25];
      pace.length = 0;
      if (mid > 20 && sharp > 0.55) { sharp = Math.max(0.5, sharp * 0.75); measure(); }
      else if (mid > 34 && !calm) { calm = true; document.documentElement.classList.add('calm'); }
    };

    const tick = (time) => {
      frame = 0;
      if (lost) return;
      const ms = Math.min(100, time - last || 16), s = ms / 1000;
      if (last) watch(time - last);
      last = time;
      const quiet = motion.still;
      const ease = (rate) => (fresh || quiet ? 1 : 1 - Math.exp(-s * rate));
      if (!quiet && !calm) clock += s * (1 + now.ripple * 1.5);

      const mx = mouse.x, my = mouse.y;
      mouse.x = mix(mouse.x, mouse.tx, ease(4.5)); mouse.y = mix(mouse.y, mouse.ty, ease(4.5));
      mouse.speed = mix(mouse.speed, Math.min(1, Math.hypot(mouse.x - mx, mouse.y - my) / Math.max(s, 0.001) * 0.6), ease(3));

      const scrolled = scrollY - lastScroll;
      lastScroll = scrollY;
      now.spin = mix(now.spin + (quiet ? 0 : scrolled / h * 0.85), 0, quiet ? 1 : 1 - Math.exp(-s * 2.6));
      now.scroll = mix(now.scroll, scrollY, ease(7));
      const to = pose(quiet ? 0 : time / 1000);
      // Leaning towards the visitor's own cursor.
      const lx = mouse.seen && !quiet ? mouse.x - 0.5 : 0, ly = mouse.seen && !quiet ? mouse.y - 0.5 : 0, pull = to.pull ?? 0.05;
      if (!entered && front.ready() > 0) {
        // It floats in from the side, turning, and settles.
        entered = time;
        Object.assign(now, { x: to.x + w * 0.12, y: to.y + h * 0.1, size: to.size * 0.72, a: to.tilt[0] - 0.7, b: to.tilt[1] + 1.9, c: to.tilt[2] + 0.5, fade: 0 });
      }
      const k = ease((to.rate ?? 5.5) * (entered ? 0.32 + 0.68 * Math.min(1, (time - entered) / 2200) ** 2 : 1));
      now.x = mix(now.x, to.x + lx * w * pull, k);
      // Carried along with the page straight away, then eased, so it never seems to drag behind.
      now.y = mix(now.y - (fresh || quiet ? 0 : scrolled * 0.45), to.y + ly * h * pull, k);
      now.size = mix(now.size, to.size, k);
      now.fade = mix(now.fade, to.fade, ease(to.fade < now.fade ? 9 : 5));
      now.dim = mix(now.dim, to.dim, ease(3.2));
      now.a = mix(now.a, to.tilt[0] + ly * 0.75 + now.spin * 0.7, k);
      now.b = mix(now.b, to.tilt[1] + lx * 0.95 + now.spin * 0.5, k);
      now.c = mix(now.c, to.tilt[2] - now.spin * 0.16, k);
      now.ripple = mix(now.ripple, ripple, ease(ripple > now.ripple ? 7 : 3));
      const wanted = mate(ink), slow = ease(3.4);
      now.ink = now.ink.map((v, i) => mix(v, ink[i], slow));
      now.mate = now.mate.map((v, i) => mix(v, wanted[i], slow));
      fresh = false;
      paint();
      if (!quiet || (!entered && front.ready() >= 0)) go();
    };
    const go = () => { if (!frame && !document.hidden) frame = requestAnimationFrame(tick); };

    addEventListener('pointermove', (e) => {
      if (e.pointerType === 'touch') return;
      mouse.tx = e.clientX / w; mouse.ty = e.clientY / h; mouse.seen = true;
    }, { passive: true });
    document.documentElement.addEventListener('pointerleave', () => { mouse.tx = 0.5; mouse.ty = 0.5; });
    addEventListener('scroll', go, { passive: true });
    document.addEventListener('visibilitychange', () => { last = 0; go(); });
    motion.on(go);
    for (const c of [far, near]) c.addEventListener('webglcontextlost', () => { lost = true; document.documentElement.classList.remove('liquid'); });
    const again = () => { measure(); lay(); go(); };
    let later = 0;
    addEventListener('resize', () => { measure(); go(); clearTimeout(later); later = setTimeout(again, 120); });
    measure();
    document.fonts.ready.then(again);
    go();
    return {
      ink: (hex) => { ink = rgb(hex); go(); },
      ripple: (v) => { ripple = motion.still ? 0 : v; },
      go,
      get at() { return { x: now.x, y: now.y, size: now.size, fade: now.fade }; },
      get sharp() { return sharp; },
    };
  };
  return { start };
})();
