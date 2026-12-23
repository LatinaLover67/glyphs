/** Draws the app and tray icons in code: a cursor folded from blue paper, number 2 of design/icon-options.png. No image tools needed. */
import { deflateSync } from 'node:zlib';
import { writeFile } from 'node:fs/promises';
import { join } from 'node:path';

const crcTable = Array.from({ length: 256 }, (_, n) => {
  let c = n;
  for (let k = 0; k < 8; k++) c = c & 1 ? 0xedb88320 ^ (c >>> 1) : c >>> 1;
  return c >>> 0;
});
const crc = (buf) => {
  let c = 0xffffffff;
  for (const b of buf) c = crcTable[(c ^ b) & 255] ^ (c >>> 8);
  return (c ^ 0xffffffff) >>> 0;
};
const chunk = (type, data) => {
  const body = Buffer.concat([Buffer.from(type), data]);
  const out = Buffer.alloc(8 + data.length + 4);
  out.writeUInt32BE(data.length, 0);
  body.copy(out, 4);
  out.writeUInt32BE(crc(body), 8 + data.length);
  return out;
};
/** Rows of red, green, blue and alpha. */
function draw(size, pixel) {
  const rows = Buffer.alloc(size * size * 4);
  const S = 4; // supersampling for smooth edges
  for (let y = 0; y < size; y++) {
    for (let x = 0; x < size; x++) {
      let r = 0, g = 0, b = 0, a = 0;
      for (let j = 0; j < S; j++) for (let i = 0; i < S; i++) {
        const c = pixel((x + (i + 0.5) / S) / size, (y + (j + 0.5) / S) / size);
        r += c[0] * c[3]; g += c[1] * c[3]; b += c[2] * c[3]; a += c[3];
      }
      const o = (y * size + x) * 4;
      if (a) { rows[o] = r / a; rows[o + 1] = g / a; rows[o + 2] = b / a; }
      rows[o + 3] = (a / (S * S)) * 255;
    }
  }
  return rows;
}
function png(size, pixel) {
  const rows = draw(size, pixel), raw = Buffer.alloc((size * 4 + 1) * size);
  for (let y = 0; y < size; y++) rows.copy(raw, y * (size * 4 + 1) + 1, y * size * 4, (y + 1) * size * 4);
  const ihdr = Buffer.alloc(13);
  ihdr.writeUInt32BE(size, 0); ihdr.writeUInt32BE(size, 4); ihdr[8] = 8; ihdr[9] = 6;
  return Buffer.concat([Buffer.from([137, 80, 78, 71, 13, 10, 26, 10]), chunk('IHDR', ihdr), chunk('IDAT', deflateSync(raw, { level: 9 })), chunk('IEND', Buffer.alloc(0))]);
}
/** The older kind of picture in an .ico file: from the bottom up, blue first, and then one bit for each point that is empty. */
function bitmap(size, pixel) {
  const rows = draw(size, pixel), line = Math.ceil(size / 32) * 4;
  const head = Buffer.alloc(40), body = Buffer.alloc(size * size * 4), empty = Buffer.alloc(line * size);
  head.writeUInt32LE(40, 0); head.writeInt32LE(size, 4); head.writeInt32LE(size * 2, 8); head.writeUInt16LE(1, 12); head.writeUInt16LE(32, 14); head.writeUInt32LE(body.length + empty.length, 20);
  for (let y = 0; y < size; y++) for (let x = 0; x < size; x++) {
    const from = (y * size + x) * 4, to = ((size - 1 - y) * size + x) * 4;
    body[to] = rows[from + 2]; body[to + 1] = rows[from + 1]; body[to + 2] = rows[from]; body[to + 3] = rows[from + 3];
    if (!rows[from + 3]) empty[(size - 1 - y) * line + (x >> 3)] |= 128 >> (x & 7);
  }
  return Buffer.concat([head, body, empty]);
}

const clamp = (v) => Math.max(0, Math.min(1, v));
const mix = (a, b, t) => a.map((c, i) => c + (b[i] - c) * clamp(t));

// On a field of 512 by 512: tip, right wing, notch, left wing. Rounded off by 36 all round.
const CURSOR = [[78, 78], [440, 212], [286, 286], [212, 440]];
const ROUND = 36;
const MIDDLE = 259;

function inCursor(x, y) {
  let inside = false, near = Infinity;
  CURSOR.forEach(([ax, ay], i) => {
    const [bx, by] = CURSOR[(i + 1) % CURSOR.length];
    if (ay > y !== by > y && x < ax + ((y - ay) * (bx - ax)) / (by - ay)) inside = !inside;
    const t = clamp(((x - ax) * (bx - ax) + (y - ay) * (by - ay)) / ((bx - ax) ** 2 + (by - ay) ** 2));
    near = Math.min(near, Math.hypot(x - ax - t * (bx - ax), y - ay - t * (by - ay)));
  });
  return inside || near < ROUND;
}

/** The fold runs from the tip to the notch: the light wing lies below it, the dark one above. */
const pixel = (paint, scale) => (u, v) => {
  const x = MIDDLE + (u * 512 - 256) / scale, y = MIDDLE + (v * 512 - 256) / scale;
  return inCursor(x, y) ? paint(x, y) : [0, 0, 0, 0];
};

/** Small sizes fill their space better and leave out the bright line along the fold. */
const appPixel = (size) => pixel((x, y) => {
  const c = y > x
    ? mix([143, 227, 255], [47, 139, 255], ((x / 330) * 0.4 + y / 512) / 1.16)
    : mix([77, 141, 255], [27, 51, 214], (x / 512 + (y / 512) * 0.6) / 1.36);
  return [...(size > 32 && Math.abs(x - y) < 2.5 * Math.SQRT2 ? mix(c, [255, 255, 255], 0.55) : c), 1];
}, size > 32 ? 1 : 1.12);

/** macOS colours this one itself, so the fold shows only as a fainter wing. */
const templatePixel = pixel((x, y) => [0, 0, 0, y > x ? 1 : 0.55], 1.12);

export async function makeIcons(dir) {
  const sizes = [256, 128, 96, 64, 48, 40, 32, 24, 20, 16];
  const pngs = new Map([256, 128].map((s) => [s, png(s, appPixel(s))]));
  // An .ico file is a small directory followed by images: PNG for the large ones,
  // and plain bitmaps for the others, because not every program reads PNG there.
  const images = sizes.map((s) => pngs.get(s) ?? bitmap(s, appPixel(s)));
  const head = Buffer.alloc(6 + 16 * sizes.length);
  head.writeUInt16LE(1, 2); head.writeUInt16LE(sizes.length, 4);
  let offset = head.length;
  sizes.forEach((s, i) => {
    const o = 6 + i * 16;
    head[o] = s % 256; head[o + 1] = s % 256;
    head.writeUInt16LE(1, o + 4); head.writeUInt16LE(32, o + 6);
    head.writeUInt32LE(images[i].length, o + 8); head.writeUInt32LE(offset, o + 12);
    offset += images[i].length;
  });
  const large = png(512, appPixel(512));
  // An .icns file is a list of typed, length-prefixed PNG images.
  const entry = (type, data) => {
    const h = Buffer.alloc(8);
    h.write(type, 0, 'latin1'); h.writeUInt32BE(data.length + 8, 4);
    return Buffer.concat([h, data]);
  };
  const icns = entry('icns', Buffer.concat([entry('ic09', large), entry('ic08', pngs.get(256)), entry('ic07', pngs.get(128))]));
  await Promise.all([
    writeFile(join(dir, 'icon.ico'), Buffer.concat([head, ...images])),
    writeFile(join(dir, 'icon.icns'), icns),
    writeFile(join(dir, 'icon.png'), large),
    writeFile(join(dir, 'tray.png'), png(32, appPixel(32))),
    writeFile(join(dir, 'trayTemplate.png'), png(18, templatePixel)),
    writeFile(join(dir, 'trayTemplate@2x.png'), png(36, templatePixel)),
  ]);
}
