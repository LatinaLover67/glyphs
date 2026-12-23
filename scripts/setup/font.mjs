/**
 * The app's typeface comes as one compressed file that holds every weight. The
 * installer is no web page and can only use ordinary font files with one weight
 * each, so this unpacks it (WOFF2) and works out the weights that are needed.
 */
import { brotliDecompressSync } from 'node:zlib';

const TAGS = 'cmap head hhea hmtx maxp name OS/2 post cvt_ fpgm glyf loca prep CFF_ VORG EBDT EBLC gasp hdmx kern LTSH PCLT VDMX vhea vmtx BASE GDEF GPOS GSUB EBSC JSTF MATH CBDT CBLC COLR CPAL SVG_ sbix acnt avar bdat bloc bsln cvar fdsc feat fmtx fvar gvar hsty just lcar mort morx opbd prop trak Zapf Silf Glat Gloc Feat Sill'.split(' ').map((t) => t.replace('_', ' '));

class Reader {
  constructor(b, at = 0) { this.b = b; this.at = at; }
  u8() { return this.b[this.at++]; }
  i8() { return (this.u8() << 24) >> 24; }
  u16() { this.at += 2; return this.b.readUInt16BE(this.at - 2); }
  i16() { this.at += 2; return this.b.readInt16BE(this.at - 2); }
  u32() { this.at += 4; return this.b.readUInt32BE(this.at - 4); }
  take(n) { this.at += n; return this.b.subarray(this.at - n, this.at); }
  /** 1 to 5 bytes, seven bits each. */
  base128() { let v = 0, c; do { c = this.u8(); v = v * 128 + (c & 127); } while (c & 128); return v; }
  /** The short form of 16 bits. */
  short() { const c = this.u8(); return c === 253 ? this.u16() : c === 255 ? this.u8() + 253 : c === 254 ? this.u8() + 506 : c; }
}

/** One point: how far from the last one, and whether it lies on the line. */
function step(flag, r) {
  const f = flag & 127, sign = (bit, v) => (bit & 1 ? v : -v);
  if (f < 10) return [0, sign(f, ((f & 14) << 7) + r.u8())];
  if (f < 20) return [sign(f, (((f - 10) & 14) << 7) + r.u8()), 0];
  if (f < 84) { const a = f - 20, b = r.u8(); return [sign(f, 1 + (a & 48) + (b >> 4)), sign(f >> 1, 1 + ((a & 12) << 2) + (b & 15))]; }
  if (f < 120) { const a = f - 84, x = r.u8(), y = r.u8(); return [sign(f, 1 + (Math.floor(a / 12) << 8) + x), sign(f >> 1, 1 + (((a % 12) >> 2) << 8) + y)]; }
  if (f < 124) { const a = r.u8(), b = r.u8(), c = r.u8(); return [sign(f, (a << 4) + (b >> 4)), sign(f >> 1, ((b & 15) << 8) + c)]; }
  const x = r.u16(), y = r.u16();
  return [sign(f, x), sign(f >> 1, y)];
}

function parts(r) {
  const out = [];
  for (let more = true; more;) {
    const flags = r.u16(), glyph = r.u16(), wide = flags & 1;
    const x = wide ? r.i16() : r.i8(), y = wide ? r.i16() : r.i8();
    out.push({ flags, glyph, x, y, scale: Buffer.from(r.take(flags & 8 ? 2 : flags & 64 ? 4 : flags & 128 ? 8 : 0)) });
    more = Boolean(flags & 32);
  }
  return out;
}

function readGlyphs(table) {
  const r = new Reader(table);
  r.u16(); r.u16();
  const count = r.u16(); r.u16();
  const sizes = Array.from({ length: 7 }, () => r.u32());
  const [contours, points, flags, glyphs, composites, boxes] = sizes.map((n) => new Reader(r.take(n)));
  boxes.take(4 * ((count + 31) >> 5));
  return Array.from({ length: count }, () => {
    const n = contours.i16();
    if (n < 0) {
      const p = parts(composites);
      if (p.some((c) => c.flags & 256)) glyphs.short();
      return { parts: p };
    }
    let end = -1, x = 0, y = 0;
    const ends = Array.from({ length: n }, () => (end += points.short())), pts = [];
    for (let i = 0; i <= end; i++) {
      const f = flags.u8(), [dx, dy] = step(f, glyphs);
      pts.push({ x: (x += dx), y: (y += dy), on: !(f >> 7) });
    }
    if (n) glyphs.short(); // Hints for small sizes, which are left out.
    return { ends, pts };
  });
}

/** How far along the line from the lightest to the boldest a weight lies, the way the font wants it counted. */
function place(tables, weight) {
  const f = new Reader(tables.fvar, 4), at = f.u16(); f.u16();
  if (f.u16() !== 1) throw new Error('Expected a font with one axis.');
  const a = new Reader(tables.fvar, at + 4), [min, normal, max] = [a.u32(), a.u32(), a.u32()].map((v) => v / 65536);
  const w = Math.max(min, Math.min(max, weight)), v = w < normal ? (w - normal) / (normal - min) : max > normal ? (w - normal) / (max - normal) : 0;
  if (!tables.avar) return v;
  const m = new Reader(tables.avar, 8), map = Array.from({ length: m.u16() }, () => [m.i16() / 16384, m.i16() / 16384]);
  const i = map.findIndex(([from]) => from >= v);
  if (i <= 0) return map[0]?.[1] ?? v;
  const [a0, b0] = map[i - 1], [a1, b1] = map[i];
  return b0 + ((v - a0) / (a1 - a0)) * (b1 - b0);
}

function pointNumbers(r) {
  let n = r.u8();
  if (n & 128) n = ((n & 127) << 8) + r.u8();
  if (!n) return null; // All of them
  const out = [];
  for (let at = 0; out.length < n;) {
    const c = r.u8();
    for (let i = 0; i <= (c & 127); i++) out.push((at += c & 128 ? r.u16() : r.u8()));
  }
  return out;
}

function deltas(r, n) {
  const out = [];
  while (out.length < n) {
    const c = r.u8();
    for (let i = 0; i <= (c & 63); i++) out.push(c & 128 ? 0 : c & 64 ? r.i16() : r.i8());
  }
  return out;
}

/** Points that are not mentioned move along with their neighbours on the same contour. */
function fill(orig, moved, given, ends) {
  let start = 0;
  for (const end of ends) {
    const known = [];
    for (let i = start; i <= end; i++) if (given[i]) known.push(i);
    if (known.length) for (let i = start; i <= end; i++) {
      if (given[i]) continue;
      const before = known.findLast((k) => k < i) ?? known.at(-1), after = known.find((k) => k > i) ?? known[0];
      const between = (axis) => {
        let [a, b] = [before, after];
        if (orig[a][axis] > orig[b][axis]) [a, b] = [b, a];
        const lo = orig[a][axis], hi = orig[b][axis], v = orig[i][axis], dl = moved[a][axis], dh = moved[b][axis];
        return lo === hi ? (dl === dh ? dl : 0) : v <= lo ? dl : v >= hi ? dh : dl + ((v - lo) / (hi - lo)) * (dh - dl);
      };
      moved[i] = { x: between('x'), y: between('y') };
    }
    start = end + 1;
  }
}

function vary(tables, glyphs, advances, at) {
  const r = new Reader(tables.gvar, 4), axes = r.u16(), sharedCount = r.u16(), sharedAt = r.u32();
  r.u16();
  const long = r.u16() & 1, dataAt = r.u32();
  const offsets = Array.from({ length: glyphs.length + 1 }, () => (long ? r.u32() : r.u16() * 2));
  const s = new Reader(tables.gvar, sharedAt), shared = Array.from({ length: sharedCount }, () => { const v = s.i16() / 16384; s.at += 2 * (axes - 1); return v; });
  return glyphs.map((g, id) => {
    const own = g.parts ? g.parts.map(({ x, y }) => ({ x, y })) : g.pts ?? [], n = own.length;
    const all = [...own, { x: 0, y: 0 }, { x: advances[id], y: 0 }, { x: 0, y: 0 }, { x: 0, y: 0 }];
    const sum = all.map(() => ({ x: 0, y: 0 }));
    if (offsets[id + 1] > offsets[id]) {
      const base = dataAt + offsets[id], h = new Reader(tables.gvar, base), info = h.u16(), d = new Reader(tables.gvar, base + h.u16());
      const heads = Array.from({ length: info & 4095 }, () => {
        const size = h.u16(), index = h.u16(), peak = index & 32768 ? h.i16() / 16384 : shared[index & 4095];
        const [from, to] = index & 16384 ? [h.i16() / 16384, h.i16() / 16384] : [Math.min(0, peak), Math.max(0, peak)];
        return { size, own: index & 8192, peak, from, to };
      });
      const common = info & 32768 ? pointNumbers(d) : null;
      let next = d.at;
      for (const t of heads) {
        const q = new Reader(tables.gvar, next); next += t.size;
        const k = t.peak === 0 || at === t.peak ? 1 : at <= t.from || at >= t.to ? 0 : at < t.peak ? (at - t.from) / (t.peak - t.from) : (t.to - at) / (t.to - t.peak);
        const which = t.own ? pointNumbers(q) : common, count = which?.length ?? all.length;
        const xs = deltas(q, count), ys = deltas(q, count);
        if (!k) continue;
        const moved = all.map(() => ({ x: 0, y: 0 })), given = all.map(() => false);
        for (let i = 0; i < count; i++) { const p = which ? which[i] : i; moved[p] = { x: xs[i], y: ys[i] }; given[p] = true; }
        if (which && g.ends) fill(all, moved, given, g.ends);
        moved.forEach((m, i) => { sum[i].x += m.x * k; sum[i].y += m.y * k; });
      }
    }
    const shift = sum[n].x, to = (i) => ({ x: Math.round(own[i].x + sum[i].x - shift), y: Math.round(own[i].y + sum[i].y) });
    return {
      advance: Math.round(advances[id] + sum[n + 1].x - shift),
      ...(g.parts ? { parts: g.parts.map((p, i) => ({ ...p, ...(p.flags & 2 ? to(i) : {}) })) } : { ends: g.ends, pts: (g.pts ?? []).map((p, i) => ({ ...p, ...to(i) })) }),
    };
  });
}

function box(all, g) {
  if (g.box) return g.box;
  let xs = [], ys = [];
  if (g.parts) for (const p of g.parts) {
    if (p.scale.length || !(p.flags & 2)) throw new Error('This font puts letters together in a way that is not supported.');
    const b = box(all, all[p.glyph]);
    if (b) { xs.push(b[0] + p.x, b[2] + p.x); ys.push(b[1] + p.y, b[3] + p.y); }
  } else { xs = g.pts.map((p) => p.x); ys = g.pts.map((p) => p.y); }
  return (g.box = xs.length ? [Math.min(...xs), Math.min(...ys), Math.max(...xs), Math.max(...ys)] : null);
}

function writeGlyph(all, g) {
  const b = box(all, g);
  if (!b) return Buffer.alloc(0);
  const out = [], i16 = (...v) => { for (const n of v) out.push((n >> 8) & 255, n & 255); };
  i16(g.parts ? -1 : g.ends.length, ...b);
  if (g.parts) g.parts.forEach((p, i) => i16((p.flags & ~(256 | 32)) | 1 | (i < g.parts.length - 1 ? 32 : 0), p.glyph, p.x, p.y));
  else {
    i16(...g.ends, 0);
    g.pts.forEach((p, i) => out.push((p.on ? 1 : 0) | (i ? 0 : 64)));
    for (const axis of ['x', 'y']) g.pts.forEach((p, i) => i16(p[axis] - (i ? g.pts[i - 1][axis] : 0)));
  }
  while (out.length % 4) out.push(0);
  return Buffer.from(out);
}

function nameTable(family) {
  const texts = [[1, family], [2, 'Regular'], [3, family], [4, family], [6, family.replace(/ /g, '')]].map(([id, t]) => [id, Buffer.from(t, 'utf16le').swap16()]);
  const head = Buffer.alloc(6 + 12 * texts.length);
  head.writeUInt16BE(texts.length, 2); head.writeUInt16BE(head.length, 4);
  let at = 0;
  texts.forEach(([id, t], i) => { [3, 1, 0x409, id, t.length, at].forEach((v, j) => head.writeUInt16BE(v, 6 + 12 * i + 2 * j)); at += t.length; });
  return Buffer.concat([head, ...texts.map(([, t]) => t)]);
}

const checksum = (b) => { let s = 0; for (let i = 0; i < b.length; i += 4) s = (s + (((b[i] ?? 0) << 24) | ((b[i + 1] ?? 0) << 16) | ((b[i + 2] ?? 0) << 8) | (b[i + 3] ?? 0))) >>> 0; return s; };

/** An ordinary font file with a single weight. */
export function oneWeight(woff2, weight, family) {
  const r = new Reader(woff2);
  if (r.u32() !== 0x774f4632) throw new Error('This is not a WOFF2 file.');
  r.u32(); r.u32();
  const count = r.u16();
  r.at = 48;
  const list = Array.from({ length: count }, () => {
    const f = r.u8(), tag = (f & 63) === 63 ? r.take(4).toString('latin1') : TAGS[f & 63], size = r.base128(), changed = /^(glyf|loca)$/.test(tag) ? f >> 6 === 0 : f >> 6 !== 0;
    return { tag, changed, size: changed ? r.base128() : size };
  });
  const data = new Reader(brotliDecompressSync(woff2.subarray(r.at))), tables = {}, changed = {};
  for (const t of list) { tables[t.tag] = Buffer.from(data.take(t.size)); changed[t.tag] = t.changed; }
  if (!changed.glyf) throw new Error('Expected packed outlines.');

  const glyphs = readGlyphs(tables.glyf), wide = tables.hhea.readUInt16BE(34), h = new Reader(tables.hmtx, changed.hmtx ? 1 : 0), advances = [];
  for (let i = 0; i < glyphs.length; i++) { advances.push(i < wide ? h.u16() : advances.at(-1)); if (i < wide && !changed.hmtx) h.i16(); }
  const made = vary(tables, glyphs, advances, place(tables, weight));

  const outlines = made.map((g) => writeGlyph(made, g)), loca = Buffer.alloc(4 * (made.length + 1)), hmtx = Buffer.alloc(4 * made.length);
  let at = 0;
  outlines.forEach((o, i) => { loca.writeUInt32BE(at, 4 * i); at += o.length; hmtx.writeUInt16BE(made[i].advance, 4 * i); hmtx.writeInt16BE(made[i].box?.[0] ?? 0, 4 * i + 2); });
  loca.writeUInt32BE(at, 4 * made.length);
  const { head, hhea } = tables, os2 = tables['OS/2'], post = Buffer.from(tables.post.subarray(0, 32));
  head.writeUInt32BE(0, 8); head.writeInt16BE(1, 50); head.writeUInt16BE(head.readUInt16BE(44) & ~3, 44);
  hhea.writeUInt16BE(made.length, 34);
  // It only ever appears as a family of its own, so the weight is not mentioned.
  os2.writeUInt16BE(400, 4);
  post.writeUInt32BE(0x00030000, 0);
  const out = { ...tables, head, hhea, post, 'OS/2': os2, name: nameTable(family), glyf: Buffer.concat(outlines), loca, hmtx };
  for (const gone of ['fvar', 'gvar', 'avar', 'HVAR', 'MVAR', 'STAT', 'cvar', 'cvt ', 'fpgm', 'prep', 'gasp', 'DSIG']) delete out[gone];

  const tags = Object.keys(out).sort(), dir = Buffer.alloc(12 + 16 * tags.length), log = Math.floor(Math.log2(tags.length));
  dir.writeUInt32BE(0x00010000, 0); dir.writeUInt16BE(tags.length, 4); dir.writeUInt16BE(16 << log, 6); dir.writeUInt16BE(log, 8); dir.writeUInt16BE(16 * tags.length - (16 << log), 10);
  const body = [];
  let where = dir.length, headAt = 0;
  tags.forEach((t, i) => {
    const b = out[t], o = 12 + 16 * i;
    if (t === 'head') headAt = where;
    dir.write(t, o, 'latin1'); dir.writeUInt32BE(checksum(b), o + 4); dir.writeUInt32BE(where, o + 8); dir.writeUInt32BE(b.length, o + 12);
    const padded = Buffer.concat([b, Buffer.alloc((4 - (b.length % 4)) % 4)]);
    body.push(padded); where += padded.length;
  });
  const font = Buffer.concat([dir, ...body]);
  font.writeUInt32BE((0xb1b0afba - checksum(font)) >>> 0, headAt + 8);
  return font;
}
