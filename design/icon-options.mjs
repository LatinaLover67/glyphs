// Ten icon ideas for Glyphs as SVG, 512 x 512.
const tile = (() => {
  const p = [];
  for (let i = 0; i < 180; i++) {
    const t = (i / 180) * 2 * Math.PI, c = Math.cos(t), s = Math.sin(t);
    p.push(`${(256 + 250 * Math.sign(c) * Math.abs(c) ** 0.4).toFixed(1)} ${(256 + 250 * Math.sign(s) * Math.abs(s) ** 0.4).toFixed(1)}`);
  }
  return `M${p.join('L')}Z`;
})();

let n = 0;
const lin = (id, a, b, x1 = 0, y1 = 0, x2 = 1, y2 = 1) => `<linearGradient id="${id}" x1="${x1}" y1="${y1}" x2="${x2}" y2="${y2}"><stop offset="0" stop-color="${a}"/><stop offset="1" stop-color="${b}"/></linearGradient>`;
const blob = (x, y, r, c, o = 1) => `<circle cx="${x}" cy="${y}" r="${r}" fill="${c}" opacity="${o}"/>`;
/** A rounded tile with a thin bright rim. */
const onTile = (u, back, inside, rim = 0.5) => `<clipPath id="${u}t"><path d="${tile}"/></clipPath><linearGradient id="${u}rim" x1="0" y1="0" x2="1" y2="1"><stop offset="0" stop-color="#fff" stop-opacity="${rim}"/><stop offset=".5" stop-color="#fff" stop-opacity="${rim * 0.15}"/><stop offset="1" stop-color="#fff" stop-opacity="${rim * 0.55}"/></linearGradient>
  <g clip-path="url(#${u}t)">${back}${inside}<path d="${tile}" fill="none" stroke="url(#${u}rim)" stroke-width="9"/></g>`;
/** Frosted glass in the shape of `s(width)`: what lies behind it, blurred and lightened, with a lit edge and a soft shadow. */
const glass = (u, s, back, { grow = 0, blur = 26, veil = [0.62, 0.22], shade = 0.35, rim = 7 } = {}) => `
  <filter id="${u}b" x="-20%" y="-20%" width="140%" height="140%"><feGaussianBlur stdDeviation="${blur}"/></filter>
  <filter id="${u}s" x="-40%" y="-40%" width="180%" height="180%"><feGaussianBlur stdDeviation="16"/></filter>
  <mask id="${u}m"><g fill="#fff" stroke="#fff">${s(grow)}</g></mask>
  <mask id="${u}r"><g fill="#fff" stroke="#fff">${s(grow)}</g><g fill="#000" stroke="#000">${s(grow - rim * 2)}</g></mask>
  <linearGradient id="${u}v" x1="0" y1="0" x2=".7" y2="1"><stop offset="0" stop-color="#fff" stop-opacity="${veil[0]}"/><stop offset="1" stop-color="#fff" stop-opacity="${veil[1]}"/></linearGradient>
  <linearGradient id="${u}e" x1="0" y1="0" x2="1" y2="1"><stop offset="0" stop-color="#fff" stop-opacity=".98"/><stop offset=".55" stop-color="#fff" stop-opacity=".3"/><stop offset="1" stop-color="#fff" stop-opacity=".75"/></linearGradient>
  <g filter="url(#${u}s)" opacity="${shade}" transform="translate(0 14)" fill="#000" stroke="#000">${s(grow)}</g>
  <g mask="url(#${u}m)"><g filter="url(#${u}b)">${back}</g><rect width="512" height="512" fill="url(#${u}v)"/></g>
  <rect width="512" height="512" fill="url(#${u}e)" mask="url(#${u}r)"/>`;

const ARROW = 'M150 150 L392 240 L288 288 L240 392 Z';
const arrow = (w) => `<path d="${ARROW}" stroke-width="${Math.max(0, w)}" stroke-linejoin="round"/>`;
const pill = (cx, top, bottom, r) => (w) => `<rect x="${cx - r - w / 2}" y="${top - w / 2}" width="${2 * r + w}" height="${bottom - top + w}" rx="${r + w / 2}" stroke="none"/>`;
const pane = (x, y, a, r) => (w) => `<rect x="${x - w / 2}" y="${y - w / 2}" width="${a + w}" height="${a + w}" rx="${r + w / 2}" stroke="none"/>`;

export const OPTIONS = [
  ['Glass cursor', (u) => {
    const back = `<defs>${lin(`${u}g`, '#1a2130', '#07090f')}<filter id="${u}f" x="-50%" y="-50%" width="200%" height="200%"><feGaussianBlur stdDeviation="46"/></filter></defs><rect width="512" height="512" fill="url(#${u}g)"/><g filter="url(#${u}f)">${blob(214, 356, 118, '#ff6a2b')}${blob(352, 330, 112, '#f0408f')}${blob(372, 196, 96, '#5a78ff')}</g>`;
    return onTile(u, back, glass(`${u}a`, (w) => `<g transform="translate(256 256) scale(1.16) translate(-262 -262)">${arrow(w)}</g>`, back, { grow: 46, blur: 34, veil: [0.94, 0.42], shade: 0.5 }), 0.35);
  }],
  ['Folded cursor', (u) => `<defs>${lin(`${u}l`, '#8fe3ff', '#2f8bff', 0, 0, 0.4, 1)}${lin(`${u}r`, '#4d8dff', '#1b33d6', 0, 0, 1, 0.6)}
    <mask id="${u}m"><path d="M78 78 L440 212 L286 286 L212 440 Z" fill="#fff" stroke="#fff" stroke-width="72" stroke-linejoin="round"/></mask></defs>
    <g mask="url(#${u}m)"><rect width="512" height="512" fill="url(#${u}r)"/><path d="M0 0 L330 330 L256 512 L0 512 Z" fill="url(#${u}l)"/><path d="M0 0 L330 330" stroke="#fff" stroke-opacity=".55" stroke-width="5"/></g>`],
  ['Orb', (u) => `<defs><clipPath id="${u}c"><circle cx="256" cy="256" r="236"/></clipPath><filter id="${u}f" x="-50%" y="-50%" width="200%" height="200%"><feGaussianBlur stdDeviation="44"/></filter><filter id="${u}h" x="-50%" y="-50%" width="200%" height="200%"><feGaussianBlur stdDeviation="11"/></filter>
    <radialGradient id="${u}e" cx=".5" cy=".5" r=".5"><stop offset=".78" stop-color="#fff" stop-opacity="0"/><stop offset="1" stop-color="#fff" stop-opacity=".75"/></radialGradient></defs>
    <g clip-path="url(#${u}c)"><rect width="512" height="512" fill="#6f7dff"/><g filter="url(#${u}f)">${blob(120, 150, 150, '#9fe8ff')}${blob(410, 190, 130, '#5a4bff')}${blob(170, 410, 150, '#ff7eb6')}${blob(370, 420, 130, '#ffb066')}${blob(270, 268, 74, '#ffffff', 0.85)}</g>
    <circle cx="256" cy="256" r="236" fill="url(#${u}e)"/><path d="M98 190 A172 172 0 0 1 236 82" fill="none" stroke="#fff" stroke-width="30" stroke-linecap="round" opacity=".9" filter="url(#${u}h)"/></g>`],
  ['Four signs', (u) => onTile(u, `<defs>${lin(`${u}g`, '#26282d', '#0a0b0d', 0, 0, 0, 1)}</defs><rect width="512" height="512" fill="url(#${u}g)"/>`,
    `<g fill="#fff"><circle cx="181" cy="181" r="59"/><path d="M272 122 H390 V240 A118 118 0 0 1 272 122 Z"/><rect x="122" y="272" width="118" height="46" rx="23"/><rect x="122" y="344" width="118" height="46" rx="23"/><path d="M331 272 L390 390 H272 Z" stroke="#fff" stroke-width="0"/></g>`, 0.3)],
  ['Three strokes', (u) => {
    const back = `<defs>${lin(`${u}g`, '#ffffff', '#dfe6ee', 0, 0, 0, 1)}</defs><rect width="512" height="512" fill="url(#${u}g)"/>`;
    const bar = (i, cx, a, b, c1, c2) => `<defs>${lin(`${u}p${i}`, c1, c2, 0, 0, 0, 1)}</defs><g fill="url(#${u}p${i})" style="mix-blend-mode:multiply">${pill(cx, a, b, 62)(0)}</g>`;
    return onTile(u, back, bar(1, 158, 190, 396, '#5fe3c4', '#12b5a0') + bar(2, 256, 92, 420, '#63b3ff', '#2f63f5') + bar(3, 354, 156, 336, '#c79bff', '#8a4df0'), 0.9);
  }],
  ['Lens', (u) => onTile(u, `<defs>${lin(`${u}g`, '#0f6f6a', '#04292f')}<radialGradient id="${u}i" cx=".38" cy=".32" r=".75"><stop offset="0" stop-color="#fff"/><stop offset=".35" stop-color="#b9ffe9"/><stop offset="1" stop-color="#1fd3a5"/></radialGradient><filter id="${u}f" x="-80%" y="-80%" width="260%" height="260%"><feGaussianBlur stdDeviation="34"/></filter></defs><rect width="512" height="512" fill="url(#${u}g)"/>`,
    `<circle cx="256" cy="256" r="92" fill="#2bf0bd" opacity=".6" filter="url(#${u}f)"/><path d="M84 256 C150 142 362 142 428 256 C362 370 150 370 84 256 Z" fill="#fff" fill-opacity=".1" stroke="#fff" stroke-width="26" stroke-linejoin="round"/><circle cx="256" cy="256" r="56" fill="url(#${u}i)"/>`, 0.4)],
  ['Two panes', (u) => {
    const back = `<defs>${lin(`${u}g`, '#ffd9a8', '#ff7561')}</defs><rect width="512" height="512" fill="url(#${u}g)"/>`;
    const first = `<defs>${lin(`${u}q`, '#6b3bd6', '#3a1c96')}</defs><g fill="url(#${u}q)">${pane(92, 92, 222, 62)(0)}</g>`;
    return onTile(u, back, first + glass(`${u}a`, pane(198, 198, 222, 62), back + first, { blur: 20, veil: [0.5, 0.18], shade: 0.25 }), 0.6);
  }],
  ['Loop', (u) => {
    // One line: under itself from the left, round the loop, and over itself to the right.
    const under = 'M118 112 C196 112 230 184 270 252 C344 372 326 424 256 424', over = 'M256 424 C186 424 168 372 242 252 C282 184 316 112 394 112';
    const s = (d, w, c, x = '') => `<path d="${d}" fill="none" stroke="${c}" stroke-width="${w}" stroke-linecap="round" ${x}/>`;
    return onTile(u, `<rect width="512" height="512" fill="#fbf8f2"/><defs><linearGradient id="${u}k" gradientUnits="userSpaceOnUse" x1="110" y1="0" x2="400" y2="0"><stop offset="0" stop-color="#ffab2e"/><stop offset=".48" stop-color="#ff4b55"/><stop offset="1" stop-color="#9b3dff"/></linearGradient><filter id="${u}f" x="-60%" y="-60%" width="220%" height="220%"><feGaussianBlur stdDeviation="9"/></filter><mask id="${u}m">${s(under, 50, '#fff')}</mask></defs>`,
      s(under, 50, `url(#${u}k)`) + `<g mask="url(#${u}m)">${s('M222 288 C250 238 268 208 288 176', 54, '#6b0a2c', `filter="url(#${u}f)" opacity=".55"`)}</g>` + s(over, 50, `url(#${u}k)`), 0.9);
  }],
  ['Text cursor', (u) => onTile(u, `<defs>${lin(`${u}g`, '#2b2166', '#0c0a24', 0, 0, 0, 1)}<filter id="${u}f" x="-200%" y="-50%" width="500%" height="200%"><feGaussianBlur stdDeviation="40"/></filter>${lin(`${u}w`, '#ffffff', '#cfc6ff', 0, 0, 0, 1)}</defs><rect width="512" height="512" fill="url(#${u}g)"/>`,
    `<rect x="196" y="120" width="120" height="272" rx="60" fill="#8b6bff" filter="url(#${u}f)"/><path d="M188 118 C230 118 256 132 256 164 C256 132 282 118 324 118 M256 160 V352 M188 394 C230 394 256 380 256 348 C256 380 282 394 324 394" fill="none" stroke="url(#${u}w)" stroke-width="38" stroke-linecap="round" stroke-linejoin="round"/>`, 0.35)],
  ['Dots', (u) => {
    const art = ['XX...', 'XXXX.', '.XXXX', '.XX..', '..X..'];
    const dots = art.flatMap((r, y) => [...r].map((c, x) => (c === 'X' ? `<circle cx="${130 + x * 67}" cy="${130 + y * 67}" r="29"/>` : ''))).join('');
    return onTile(u, `<defs>${lin(`${u}g`, '#e6ff6b', '#bdf02c', 0, 0, 0, 1)}</defs><rect width="512" height="512" fill="url(#${u}g)"/>`, `<g fill="#10130a">${dots}</g>`, 0.7);
  }],
];

export const svg = (i, size) => `<svg xmlns="http://www.w3.org/2000/svg" width="${size}" height="${size}" viewBox="0 0 512 512">${OPTIONS[i][1](`i${i}x${n++}`)}</svg>`;

/** One sheet: each option large, and at the sizes of a taskbar on light and dark. */
export const sheet = () => `<!doctype html><meta charset="utf-8"><style>
  body { margin: 0; padding: 44px 40px 40px; width: 1520px; box-sizing: border-box; background: #eceef1; font: 500 19px "Segoe UI Variable Text", "Segoe UI", sans-serif; color: #14171c; }
  main { display: grid; grid-template-columns: repeat(5, 1fr); gap: 24px; }
  figure { margin: 0; padding: 26px 0 22px; border-radius: 26px; background: #fff; text-align: center; position: relative; }
  figure > svg { display: block; margin: 26px auto 18px; }
  b { position: absolute; left: 18px; top: 14px; font-size: 24px; font-weight: 650; }
  .bars { display: flex; justify-content: center; gap: 8px; margin-top: 16px; }
  .bars span { display: flex; align-items: center; gap: 12px; padding: 8px 14px; border-radius: 10px; background: #e6e9ee; }
  .bars span + span { background: #1d2026; }
</style><main>${OPTIONS.map(([name], i) => `<figure><b>${i + 1}</b>${svg(i, 176)}${name}<div class="bars">${`<span>${svg(i, 32)}${svg(i, 16)}</span>`}${`<span>${svg(i, 32)}${svg(i, 16)}</span>`}</div></figure>`).join('')}</main>`;
