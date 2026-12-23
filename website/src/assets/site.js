'use strict';
{
  const $ = (id) => document.getElementById(id);
  const root = document.documentElement;
  const still = matchMedia('(prefers-reduced-motion: reduce)');

  // ---- The accent colour, for the whole page --------------------------------------------------
  const INKS = [
    ['#8b3dff', 'Purple'], ['#5b5bff', 'Indigo'], ['#0a7cff', 'Blue'], ['#00b8d9', 'Cyan'], ['#00b86b', 'Green'],
    ['#ffc400', 'Yellow'], ['#ff4f00', 'Orange'], ['#f5222d', 'Red'], ['#ff5ca8', 'Pink'], ['#e5006d', 'Magenta'],
  ];
  const setInk = (hex) => {
    const [r, g, b] = [1, 3, 5].map((i) => { const c = parseInt(hex.slice(i, i + 2), 16) / 255; return c <= 0.04045 ? c / 12.92 : ((c + 0.055) / 1.055) ** 2.4; });
    const dark = 0.2126 * r + 0.7152 * g + 0.0722 * b > 0.179; // black reads better than white above this
    root.style.setProperty('--ink', hex);
    root.style.setProperty('--on-ink', dark ? '#0a0912' : '#ffffff');
    root.classList.toggle('dark-on-ink', dark);
    document.querySelector('meta[name=theme-color]').content = hex;
    for (const el of document.querySelectorAll('#inks button')) {
      const on = el.dataset.ink === hex;
      el.setAttribute('aria-checked', on);
      el.tabIndex = on ? 0 : -1;
    }
  };
  const remember = (hex) => { setInk(hex); try { localStorage.setItem('ink', hex); } catch { /* private window */ } };
  const inks = $('inks');
  if (inks) {
    for (const [hex, name] of INKS) {
      const el = document.createElement('button');
      el.type = 'button';
      el.dataset.ink = hex;
      el.title = name;
      el.style.setProperty('--c', hex);
      el.setAttribute('role', 'radio');
      el.setAttribute('aria-label', name);
      el.addEventListener('click', () => remember(hex));
      inks.append(el);
    }
    inks.addEventListener('keydown', (e) => {
      const step = { ArrowRight: 1, ArrowDown: 1, ArrowLeft: -1, ArrowUp: -1 }[e.key];
      if (!step) return;
      e.preventDefault();
      const all = [...inks.children];
      const next = all[(all.indexOf(document.activeElement) + step + all.length) % all.length];
      remember(next.dataset.ink);
      next.focus();
    });
  }
  let saved = '';
  try { saved = localStorage.getItem('ink') ?? ''; } catch { /* private window */ }
  setInk(INKS.some(([hex]) => hex === saved) ? saved : INKS[0][0]);

  // ---- The portal: the app's cursor, cut out of the page ----------------------------------------
  const scene = $('scene');
  if (scene) {
    const portal = scene.closest('.portal'), stage = scene.parentElement, intro = stage.querySelector('.intro');
    const edge = $('edge'), line = edge.firstElementChild;
    // On a field of 512; (225, 225) is the middle of the largest circle that fits inside, 122 wide.
    const MID = 225, FIT = 122;
    let w = 0, h = 0, rest = { x: 0, y: 0, s: 1 }, full = 1, lean = { x: 0, y: 0 }, aim = { x: 0, y: 0 }, queued = false;

    const shape = (cx, cy, s) => {
      const p = (x, y) => `${(cx + (x - MID) * s).toFixed(1)} ${(cy + (y - MID) * s).toFixed(1)}`;
      const a = `A${(36 * s).toFixed(1)} ${(36 * s).toFixed(1)} 0 0 1 `;
      return `M${p(90.5, 44.2)}L${p(452.5, 178.2)}${a}${p(455.6, 244.4)}L${p(313, 313)}L${p(244.4, 455.6)}${a}${p(178.2, 452.5)}L${p(44.2, 90.5)}${a}${p(90.5, 44.2)}Z`;
    };
    const measure = () => {
      w = stage.clientWidth; h = stage.clientHeight;
      if (w > 820) {
        const size = Math.min(w * 0.5, h * 0.84, 800);
        rest = { x: Math.min(w * 0.7, w / 2 + 330), y: h * 0.47, s: size / 512 };
      } else {
        // Below the words, as large as the space there allows.
        const top = intro.offsetTop + intro.offsetHeight + 26;
        const size = Math.max(150, Math.min(w * 0.94, (h - top - 20) / 0.86));
        rest = { x: w / 2 - size * 0.06, y: top + size * 0.37, s: size / 512 };
      }
      full = (Math.hypot(w, h) / 2 / FIT) * 1.03;
    };
    const draw = () => {
      queued = false;
      const reach = portal.offsetHeight - h;
      const p = Math.min(1, Math.max(0, (scrollY - portal.offsetTop) / (reach * 0.8)));
      const open = p >= 1;
      if (open !== scene.classList.contains('open')) {
        scene.classList.toggle('open', open);
        if (open) begin(); else rewind();
      }
      edge.style.display = open ? 'none' : '';
      if (open) { scene.style.clipPath = 'none'; return; }
      lean.x += (aim.x - lean.x) * 0.09; lean.y += (aim.y - lean.y) * 0.09;
      const e = p * p * (3 - 2 * p);
      const s = rest.s * (full / rest.s) ** e;
      const x = rest.x + (w / 2 - rest.x) * e + lean.x * (1 - e), y = rest.y + (h / 2 - rest.y) * e + lean.y * (1 - e);
      const d = shape(x, y, s);
      scene.style.clipPath = `path("${d}")`;
      line.setAttribute('d', d);
      if (Math.abs(aim.x - lean.x) + Math.abs(aim.y - lean.y) > 0.3) queue();
    };
    const queue = () => { if (!queued) { queued = true; requestAnimationFrame(draw); } };
    addEventListener('scroll', queue, { passive: true });
    const resized = new ResizeObserver(() => { measure(); queue(); });
    resized.observe(stage);
    resized.observe(intro);
    // The window leans a little towards the visitor's own cursor.
    if (matchMedia('(hover: hover)').matches && !still.matches) {
      stage.addEventListener('pointermove', (e) => { aim = { x: (e.clientX / w - 0.5) * 34, y: (e.clientY / h - 0.5) * 34 }; queue(); });
    }
    $('open').addEventListener('click', (e) => {
      e.preventDefault();
      scrollTo({ top: portal.offsetTop + portal.offsetHeight - h, behavior: still.matches ? 'auto' : 'smooth' });
    });

    // ---- The demo -----------------------------------------------------------------------------
    const desk = $('desk'), space = $('space'), pointer = $('pointer'), label = $('label'), panel = $('panel');
    const said = $('said'), status = $('status'), ask = $('ask'), chips = $('chips'), stop = $('stop'), hint = $('hint'), note = $('note'), glow = $('glow');
    const ink = space.querySelector('.ink');
    let run = 0, played = false, at = { x: 0, y: 0 };

    const over = new Error('over');
    const wait = (ms, mine) => new Promise((go, no) => setTimeout(() => (mine === run ? go() : no(over)), still.matches ? Math.min(ms, 250) : ms));
    const say = (text, kind = '') => {
      const el = document.createElement('span');
      el.className = kind === 'busy' ? 'swap shimmer' : 'swap';
      el.textContent = text;
      status.replaceChildren(el);
      status.hidden = false;
      if (kind === 'done') {
        const seal = document.createElement('span');
        seal.className = 'seal';
        seal.innerHTML = '<svg viewBox="0 0 20 20"><path pathLength="1" d="m4.500 10.500 3.700 3.700 7.300-8"/></svg>';
        status.prepend(seal);
      }
    };
    const put = (x, y) => {
      at = { x, y };
      pointer.style.transform = `translate(${x}px, ${y}px)`;
      pointer.classList.toggle('flip', x > desk.clientWidth - 230);
    };
    const spot = (name, fx = 0.5, fy = 0.5) => {
      const a = desk.querySelector(`.window:not([hidden]) [data-at="${name}"]`).getBoundingClientRect(), d = desk.getBoundingClientRect();
      return { x: a.left - d.left + a.width * fx, y: a.top - d.top + a.height * fy, box: a, desk: d };
    };
    // A curved flight, as in the app.
    const fly = (to, text, mine) => new Promise((go, no) => {
      label.textContent = text;
      pointer.classList.add('shown');
      const from = { ...at }, far = Math.hypot(to.x - from.x, to.y - from.y), ms = still.matches ? 1 : 360 + far * 0.7;
      const bend = { x: (from.x + to.x) / 2 - (to.y - from.y) * 0.18, y: (from.y + to.y) / 2 + (to.x - from.x) * 0.18 };
      const t0 = performance.now();
      const step = (now) => {
        if (mine !== run) return no(over);
        const t = Math.min(1, Math.max(0, (now - t0) / ms)), e = 1 - (1 - t) ** 3, u = 1 - e;
        put(u * u * from.x + 2 * u * e * bend.x + e * e * to.x, u * u * from.y + 2 * u * e * bend.y + e * e * to.y);
        if (t < 1) requestAnimationFrame(step); else go();
      };
      requestAnimationFrame(step);
    });
    const click = async (mine) => {
      pointer.classList.remove('press');
      void pointer.offsetWidth;
      pointer.classList.add('press');
      await wait(170, mine);
    };
    const type = async (name, text, mine) => {
      const el = desk.querySelector(`[data-type="${name}"]`);
      for (let i = 2; i < text.length + 2; i += 2) { el.textContent = text.slice(0, i); await wait(22, mine); }
    };
    const show = (name) => {
      for (const el of desk.querySelectorAll('.window')) {
        el.classList.toggle('new', el.hidden && el.dataset.window === name);
        el.hidden = el.dataset.window !== name;
      }
    };
    const rest_ = () => {
      run++;
      ask.hidden = stop.hidden = true;
      chips.hidden = false;
      glow.classList.remove('on');
      pointer.classList.remove('shown');
      hint.textContent = 'What next?';
    };
    const clear = () => {
      ink.classList.remove('draw');
      note.hidden = true;
      scene.classList.remove('night-out');
      for (const el of desk.querySelectorAll('[data-type]')) el.textContent = '';
    };
    function rewind() {
      rest_();
      said.hidden = status.hidden = true;
      hint.textContent = 'What should I do?';
      played = false;
      clear();
      show('dark');
    }
    function begin() { if (!played) { played = true; void start('dark', 900); } }

    const TASKS = {
      dark: async (mine) => {
        await fly(spot('dark', 0.5, 0.4), 'Choosing Dark', mine);
        await click(mine);
        scene.classList.add('night-out');
        await wait(500, mine);
        say('Dark mode is on', 'done');
      },
      mail: async (mine) => {
        const m = desk.querySelector('.mail').getBoundingClientRect(), d = desk.getBoundingClientRect();
        await fly({ x: m.left - d.left + 90, y: m.top - d.top + 20 }, 'Writing the email', mine);
        await click(mine);
        await type('to', 'Dana', mine);
        await type('subject', 'Notes from today', mine);
        await type('letter', 'Hi Dana,\nhere are the notes from today. We start with the poster and meet again on Friday.', mine);
        await fly(spot('send'), 'Waiting for your OK', mine);
        glow.classList.remove('on');
        status.hidden = true;
        ask.hidden = false;
        const ok = await new Promise((go, no) => {
          $('allow').onclick = () => go(true);
          $('deny').onclick = () => go(false);
          const id = setInterval(() => { if (mine !== run) { clearInterval(id); no(over); } }, 200);
        });
        ask.hidden = true;
        if (!ok) return say('Not sent. The draft is still there');
        label.textContent = 'Sending';
        await click(mine);
        say('Sent to Dana', 'done');
      },
      show: async (mine) => {
        const s = spot('downloads', 0.9, 0.7);
        await fly(s, 'Showing you', mine);
        const b = s.box, o = space.getBoundingClientRect();
        const x = b.left - o.left + 40, y = b.top - o.top + b.height / 2, rx = 58, ry = b.height / 2 + 7;
        const d = `M${x - rx + 6} ${y - ry * 0.5}C${x - rx * 0.4} ${y - ry * 1.5} ${x + rx * 1.1} ${y - ry * 1.2} ${x + rx} ${y + 2}C${x + rx * 0.9} ${y + ry * 1.4} ${x - rx * 1.1} ${y + ry * 1.3} ${x - rx} ${y}C${x - rx} ${y - ry * 0.7} ${x - rx * 0.4} ${y - ry} ${x + 6} ${y - ry * 1.05}`;
        for (const el of ink.children) el.setAttribute('d', d);
        ink.classList.add('draw');
        await wait(600, mine);
        note.textContent = 'They are in here';
        note.style.left = `${x + rx + 18}px`;
        note.style.top = `${y + 24}px`;
        note.hidden = false;
        label.textContent = '';
        say('Look at the circle', 'done');
        await wait(1200, mine);
      },
    };
    async function start(name, delay = 0) {
      const mine = ++run;
      clear();
      show(name);
      said.hidden = true;
      status.hidden = true;
      try {
        await wait(delay, mine);
        const p = document.createElement('p');
        p.textContent = chips.querySelector(`[data-task="${name}"] .wide`).textContent;
        said.replaceChildren(p);
        said.hidden = false;
        chips.hidden = true;
        stop.hidden = false;
        hint.textContent = 'Change direction';
        glow.classList.add('on');
        say('Looking at the screen', 'busy');
        const b = panel.getBoundingClientRect(), d = desk.getBoundingClientRect();
        put(b.left - d.left + b.width * 0.8, b.top - d.top + 30);
        await wait(800, mine);
        say('Working', 'busy');
        await TASKS[name](mine);
        await wait(700, mine);
        rest_();
      } catch (e) {
        if (e !== over) throw e;
      }
    }
    for (const el of chips.children) el.addEventListener('click', () => void start(el.dataset.task));
    const halt = () => { if (!stop.hidden) { rest_(); say('Stopped'); } };
    stop.addEventListener('click', halt);
    let esc = 0;
    addEventListener('keydown', (e) => { if (e.key !== 'Escape' || e.repeat) return; if (e.timeStamp - esc < 500) halt(); esc = e.timeStamp; });

    measure();
    draw();
    scene.classList.add('cut');
  }

  // ---- The key to talk ----------------------------------------------------------------------------
  const key = $('key');
  if (key) {
    const heard = $('heard'), caption = $('caption'), wave = heard.querySelector('.wave');
    const LINES = ['Open my downloads and sort them by date', 'Make this window half the screen', 'What does this error mean?', 'Search YouTube for lo-fi'];
    let n = 0, timer = 0, raf = 0, held = false, visible = false;
    for (let i = 0; i < 20; i++) {
      const bar = document.createElementNS('http://www.w3.org/2000/svg', 'rect');
      for (const [k, v] of Object.entries({ x: i * 6 + 1, y: 2, width: 3, height: 24, rx: 1.5 })) bar.setAttribute(k, v);
      wave.append(bar);
    }
    const ripple = (now) => {
      [...wave.children].forEach((el, i) => { el.style.transform = `scaleY(${0.14 + 0.8 * Math.abs(Math.sin(now / 170 + i * 0.9) * Math.sin(now / 410 + i * 0.35))})`; });
      raf = still.matches ? 0 : requestAnimationFrame(ripple);
    };
    const down = () => {
      if (held) return;
      held = true;
      key.classList.add('held');
      heard.classList.add('on');
      caption.replaceChildren();
      const words = LINES[n++ % LINES.length].split(' ');
      raf = requestAnimationFrame(ripple);
      timer = setInterval(() => {
        const el = document.createElement('span');
        el.className = 'word';
        el.textContent = `${words.shift()} `;
        caption.append(el);
        if (!words.length) clearInterval(timer);
      }, 260);
    };
    const up = () => {
      if (!held) return;
      held = false;
      clearInterval(timer);
      cancelAnimationFrame(raf);
      key.classList.remove('held');
      heard.classList.remove('on');
      if (!caption.childElementCount) caption.textContent = 'A short touch does nothing. Hold it a little longer';
    };
    key.addEventListener('pointerdown', (e) => { if (e.button === 0) { key.setPointerCapture(e.pointerId); down(); } });
    for (const kind of ['pointerup', 'pointercancel', 'blur']) key.addEventListener(kind, up);
    key.addEventListener('contextmenu', (e) => e.preventDefault());
    new IntersectionObserver(([e]) => { visible = e.isIntersecting; if (!visible) up(); }).observe(key);
    const ours = (e) => (visible && e.code === 'ControlRight') || (document.activeElement === key && (e.code === 'Space' || e.code === 'Enter'));
    addEventListener('keydown', (e) => { if (ours(e)) { if (e.code !== 'ControlRight') e.preventDefault(); if (!e.repeat) down(); } });
    addEventListener('keyup', (e) => { if (ours(e)) up(); });
    addEventListener('blur', up);
  }
}
