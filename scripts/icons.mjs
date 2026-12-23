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
function png(size, pixel) {
  const raw = Buffer.alloc((size * 4 + 1) * size);
  const S = 4; // supersampling for smooth edges
  for (let y = 0; y < size; y++) {
    for (let x = 0; x < size; x++) {
      let r = 0, g = 0, b = 0, a = 0;
      for (let j = 0; j < S; j++) for (let i = 0; i < S; i++) {
        const c = pixel((x + (i + 0.5) / S) / size, (y + (j + 0.5) / S) / size);
        r += c[0] * c[3]; g += c[1] * c[3]; b += c[2] * c[3]; a += c[3];
      }
      const o = y * (size * 4 + 1) + 1 + x * 4;
      if (a) { raw[o] = r / a; raw[o + 1] = g / a; raw[o + 2] = b / a; }
      raw[o + 3] = (a / (S * S)) * 255;
    }
  }
  const ihdr = Buffer.alloc(13);
  ihdr.writeUInt32BE(size, 0); ihdr.writeUInt32BE(size, 4); ihdr[8] = 8; ihdr[9] = 6;
  return Buffer.concat([Buffer.from([137, 80, 78, 71, 13, 10, 26, 10]), chunk('IHDR', ihdr), chunk('IDAT', deflateSync(raw, { level: 9 })), chunk('IEND', Buffer.alloc(0))]);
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
  const sizes = [256, 128, 64, 48, 32, 16];
  const images = sizes.map((s) => png(s, appPixel(s)));
  // An .ico file is a small directory followed by PNG images.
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
  const icns = entry('icns', Buffer.concat([entry('ic09', large), entry('ic08', images[0]), entry('ic07', images[1])]));
  await Promise.all([
    writeFile(join(dir, 'icon.ico'), Buffer.concat([head, ...images])),
    writeFile(join(dir, 'icon.icns'), icns),
    writeFile(join(dir, 'icon.png'), large),
    writeFile(join(dir, 'tray.png'), png(32, appPixel(32))),
    writeFile(join(dir, 'trayTemplate.png'), png(18, templatePixel)),
    writeFile(join(dir, 'trayTemplate@2x.png'), png(36, templatePixel)),
  ]);
}
