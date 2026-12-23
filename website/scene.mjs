/** Draws the desktop's wallpaper: mountains folded from blue paper, like the app's icon. */
const W = 1600, H = 1000;

// Far to near. Each peak: tip x, tip y, half width, where the fold meets the ground.
const LAYERS = [
  { light: ['#e3f6ff', '#c4eaff'], dark: ['#b3dcff', '#a5d3ff'], peaks: [[120, 470, 300, 40], [520, 420, 330, -60], [930, 452, 300, 50], [1390, 398, 360, -70]] },
  { light: ['#bdeaff', '#8fd3ff'], dark: ['#7db9ff', '#6fabff'], peaks: [[300, 560, 340, 70], [760, 520, 330, -50], [1180, 470, 360, 60], [1600, 560, 300, -40]] },
  { light: ['#8fe3ff', '#4fa6ff'], dark: ['#4d8dff', '#3a6ef2'], peaks: [[40, 650, 360, 60], [560, 690, 340, -70], [1010, 610, 350, 70], [1440, 600, 380, -60]] },
  { light: ['#5fb8ff', '#2f8bff'], dark: ['#2f62ee', '#1b33d6'], peaks: [[270, 800, 420, -80], [820, 830, 400, 90], [1290, 770, 430, -70], [1660, 830, 300, 60]] },
];

export function scene() {
  let defs = '', body = '';
  LAYERS.forEach((l, n) => {
    for (const side of ['light', 'dark']) {
      defs += `<linearGradient id="${side}${n}" x1="0" y1="0" x2="${side === 'light' ? 0.2 : 0.7}" y2="1"><stop stop-color="${l[side][0]}"/><stop offset="1" stop-color="${l[side][1]}"/></linearGradient>`;
    }
    for (const [x, y, half, fold] of l.peaks) {
      const foot = x + fold, knee = [x + fold * 0.9 - 26, y + (H - y) * 0.42];
      body += `<path fill="url(#light${n})" d="M${x} ${y}L${knee.map(Math.round).join(' ')}L${foot} ${H}H${x - half * 1.5}Z"/>`;
      body += `<path fill="url(#dark${n})" d="M${x} ${y}L${x + half * 1.5} ${H}H${foot}L${knee.map(Math.round).join(' ')}Z"/>`;
      body += `<path stroke="#fff" stroke-opacity=".5" stroke-width="2" fill="none" d="M${x} ${y}L${knee.map(Math.round).join(' ')}L${foot} ${H}"/>`;
    }
  });
  return `<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 ${W} ${H}" preserveAspectRatio="xMidYMid slice"><defs><linearGradient id="sky" x1="0" y1="0" x2="0" y2="1"><stop stop-color="#4f9dff"/><stop offset=".3" stop-color="#9bdcff"/><stop offset=".62" stop-color="#f3fbff"/></linearGradient>${defs}</defs><path fill="url(#sky)" d="M0 0H${W}V${H}H0Z"/><circle cx="1090" cy="300" r="92" fill="#fff"/>${body}</svg>\n`;
}
