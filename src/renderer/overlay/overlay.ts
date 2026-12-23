import type { OverlayEvent, Shape } from '../../shared/state.ts';
import { setMotion, still } from '../still.ts';

/**
 * Click-through layer over one display: the agent's cursor and its trail, the
 * frame that says "this screen is being watched", and drawings.
 */
const NS = 'http://www.w3.org/2000/svg';

const root = document.documentElement;
const cursor = document.getElementById('cursor')!;
const label = document.getElementById('label')!;
const target = document.getElementById('target')!;
const drawings = document.getElementById('drawings')!;
const notes = document.getElementById('notes')!;
const canvas = document.getElementById('trail') as HTMLCanvasElement;
const ctx = canvas.getContext('2d')!;

let pos = { x: innerWidth / 2, y: innerHeight * 0.8 };
let placed = false;
let flight: { from: { x: number; y: number }; to: { x: number; y: number }; bend: { x: number; y: number }; t0: number; ms: number } | null = null;
let trail: { x: number; y: number; t: number }[] = [];
let raf = 0;
let hideTimer = 0;

const TRAIL_MS = 520;

function size(): void {
  canvas.width = innerWidth * devicePixelRatio;
  canvas.height = innerHeight * devicePixelRatio;
}
addEventListener('resize', size);
size();

function place(): void {
  cursor.style.transform = `translate(${pos.x}px, ${pos.y}px)`;
  // Keep the label on screen near the right and bottom edges.
  cursor.classList.toggle('flip', pos.x > innerWidth - 280);
  cursor.classList.toggle('above', pos.y > innerHeight - 80);
}

function frame(now: number): void {
  raf = 0;
  if (flight) {
    const t = Math.min(1, (now - flight.t0) / flight.ms);
    const e = 1 - (1 - t) ** 3;
    const { from, to, bend } = flight;
    const u = 1 - e;
    pos = { x: u * u * from.x + 2 * u * e * bend.x + e * e * to.x, y: u * u * from.y + 2 * u * e * bend.y + e * e * to.y };
    trail.push({ ...pos, t: now });
    if (t === 1) flight = null;
    place();
  }

  trail = trail.filter((p) => now - p.t < TRAIL_MS);
  ctx.setTransform(devicePixelRatio, 0, 0, devicePixelRatio, 0, 0);
  ctx.clearRect(0, 0, innerWidth, innerHeight);
  if (trail.length > 1) {
    ctx.strokeStyle = getComputedStyle(root).getPropertyValue('--ink');
    ctx.lineCap = 'round';
    for (let i = 1; i < trail.length; i++) {
      const a = trail[i - 1]!, b = trail[i]!;
      const life = 1 - (now - b.t) / TRAIL_MS;
      ctx.globalAlpha = life * 0.8;
      ctx.lineWidth = 0.5 + life * 3.5;
      ctx.beginPath();
      ctx.moveTo(a.x, a.y);
      ctx.lineTo(b.x, b.y);
      ctx.stroke();
    }
    ctx.globalAlpha = 1;
  }
  if (flight || trail.length) kick();
}
function kick(): void {
  raf ||= requestAnimationFrame(frame);
}

function fly(x: number, y: number, ms: number): void {
  if (!placed || still() || ms <= 0) {
    pos = { x, y };
    placed = true;
    flight = null;
    place();
    return;
  }
  const dx = x - pos.x, dy = y - pos.y;
  const d = Math.hypot(dx, dy);
  // A slight arc reads as a hand; a ruler-straight line reads as a script.
  const k = Math.min(0.12, 40 / (d + 1)) * (dx > 0 ? -1 : 1);
  flight = { from: { ...pos }, to: { x, y }, bend: { x: pos.x + dx / 2 - dy * k, y: pos.y + dy / 2 + dx * k }, t0: performance.now(), ms };
  kick();
}

function ripple(x: number, y: number, count: number): void {
  cursor.classList.remove('press');
  void cursor.offsetWidth;
  cursor.classList.add('press');
  for (let i = 0; i < Math.min(count, 3); i++) {
    const r = document.createElement('div');
    r.className = 'ripple';
    r.style.left = `${x}px`;
    r.style.top = `${y}px`;
    r.style.animationDelay = `${i * 90}ms`;
    r.addEventListener('animationend', () => r.remove());
    document.body.append(r);
  }
}

// ---- Drawings: the same line as the trail, drawn as if by hand ----------------------

function path(d: string, index: number): SVGPathElement[] {
  // White underneath keeps the stroke readable on any background.
  return ['halo', 'stroke'].map((cls) => {
    const p = document.createElementNS(NS, 'path');
    p.setAttribute('d', d);
    p.setAttribute('class', cls);
    p.setAttribute('pathLength', '1');
    p.style.animationDelay = `${index * 160}ms`;
    drawings.append(p);
    return p;
  });
}

function note(text: string, x: number, y: number, index: number, anchor: 'start' | 'middle' = 'middle'): void {
  const n = document.createElement('div');
  n.className = 'note';
  n.textContent = text;
  n.style.animationDelay = `${index * 160 + 220}ms`;
  notes.append(n);
  const w = n.offsetWidth, h = n.offsetHeight;
  const left = anchor === 'middle' ? x - w / 2 : x;
  n.style.left = `${Math.max(8, Math.min(innerWidth - w - 8, left))}px`;
  n.style.top = `${Math.max(8, Math.min(innerHeight - h - 8, y))}px`;
}

const NOTE_ROOM = 46;

function circlePath(x: number, y: number, rx: number, ry: number): string {
  // Slightly off-round, with an overlap where the ends meet, like a pen circle.
  const steps = 72;
  const pts: string[] = [];
  for (let i = 0; i <= steps; i++) {
    const a = -2.2 + (i / steps) * Math.PI * 2.12;
    const drift = 3 * Math.sin(a * 2 + 0.6) * Math.min(1, ry / 40) + 3 * (i / steps);
    pts.push(`${i ? 'L' : 'M'}${(x + Math.cos(a) * (rx + drift)).toFixed(1)} ${(y + Math.sin(a) * (ry + drift)).toFixed(1)}`);
  }
  return pts.join('');
}

function draw(shapes: Shape[], offset: number): void {
  shapes.forEach((s, n) => {
    const i = n + offset;
    if (s.kind === 'text') return note(s.text, s.x, s.y, i, 'start');
    if (s.kind === 'circle') {
      path(circlePath(s.x, s.y, s.rx, s.ry), i);
      const below = s.y + s.ry + NOTE_ROOM < innerHeight;
      if (s.label) note(s.label, s.x, below ? s.y + s.ry + 12 : s.y - s.ry - NOTE_ROOM, i);
    } else if (s.kind === 'box') {
      const g = 5, r = 7, x = s.x - g, y = s.y - g, w = s.width + g * 2, h = s.height + g * 2;
      path(`M${x + r} ${y}h${w - 2 * r}q${r} 0 ${r} ${r}v${h - 2 * r}q0 ${r} ${-r} ${r}h${-(w - 2 * r)}q${-r} 0 ${-r} ${-r}v${-(h - 2 * r)}q0 ${-r} ${r} ${-r}z`, i);
      const below = y + h + NOTE_ROOM < innerHeight;
      if (s.label) note(s.label, s.x + s.width / 2, below ? y + h + 9 : y - NOTE_ROOM + 6, i);
    } else {
      const dx = s.x2 - s.x1, dy = s.y2 - s.y1;
      const d = Math.hypot(dx, dy) || 1;
      const cx = s.x1 + dx / 2 - dy * 0.14, cy = s.y1 + dy / 2 + dx * 0.14;
      const a = Math.atan2(s.y2 - cy, s.x2 - cx);
      const head = Math.min(18, d * 0.35);
      const wing = (o: number): string => `${(s.x2 - Math.cos(a + o) * head).toFixed(1)} ${(s.y2 - Math.sin(a + o) * head).toFixed(1)}`;
      path(`M${s.x1} ${s.y1}Q${cx} ${cy} ${s.x2} ${s.y2}M${wing(0.5)}L${s.x2} ${s.y2}L${wing(-0.5)}`, i);
      if (s.label) note(s.label, s.x1, dy > 0 ? s.y1 - NOTE_ROOM + 6 : s.y1 + 8, i);
    }
  });
}

function clearDrawings(): void {
  for (const el of [...drawings.children, ...notes.children]) {
    if (still()) el.remove();
    else void el.animate({ opacity: 0, filter: 'blur(5px)' }, { duration: 140, easing: 'ease-in', fill: 'forwards' }).finished.then(() => el.remove());
  }
}

/** A new label comes into focus; the same one again stays still. */
function say(text: string): void {
  if (label.textContent !== text) {
    label.textContent = text;
    if (!still()) label.animate({ opacity: [0, 1], filter: ['blur(5px)', 'none'] }, { duration: 220, easing: 'ease-out' });
  }
}

window.bridge.on('overlay', (e: OverlayEvent) => {
  switch (e.t) {
    case 'cursor':
      clearTimeout(hideTimer);
      cursor.classList.add('shown');
      if (e.label) say(e.label);
      label.hidden = !label.textContent;
      return fly(e.x, e.y, e.ms);
    case 'press':
      return ripple(e.x, e.y, e.count);
    case 'typing':
      label.classList.toggle('typing', Boolean(e.text));
      if (e.text) label.textContent = e.text;
      label.hidden = !label.textContent;
      return;
    case 'mode':
      document.body.dataset.mode = e.mode;
      if (e.mode === 'off') {
        target.hidden = true;
        hideTimer = window.setTimeout(() => {
          cursor.classList.remove('shown');
          label.textContent = '';
          placed = false;
        }, 260);
      }
      return;
    case 'target':
      target.hidden = !e.rect;
      if (e.rect) Object.assign(target.style, { left: `${e.rect.x - 5}px`, top: `${e.rect.y - 5}px`, width: `${e.rect.width + 10}px`, height: `${e.rect.height + 10}px` });
      return;
    case 'draw':
      if (e.replace) clearDrawings();
      return draw(e.shapes, 0);
    case 'clear':
      return clearDrawings();
    case 'style':
      return look(e);
  }
});

function look(s: { ink: string; cursorInk: string; motion: 'on' | 'system' | 'off' }): void {
  root.style.setProperty('--ink', s.cursorInk || s.ink);
  setMotion(s.motion);
}
void window.bridge.call('settings:get').then(look);
