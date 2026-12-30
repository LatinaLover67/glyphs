'use strict';
{
  const $ = (id) => document.getElementById(id);
  const root = document.documentElement;
  let light = null; // the moving picture, once it runs

  // ---- The installer for this computer. Phones get the one for Windows, and are not told that they are one. ----
  const ua = navigator.userAgent, phone = /Android|iPhone|iPad|CrOS/.test(ua) || (/Mac/.test(ua) && navigator.maxTouchPoints > 1);
  const system = phone ? '' : /Macintosh/.test(ua) ? 'mac' : /Linux/.test(ua) ? 'linux' : /Windows/.test(ua) ? 'win' : '';
  const names = { win: 'Windows', mac: 'Mac', linux: 'Linux' };
  const offer = (which) => {
    const file = document.querySelector(`[data-for="${which}"]`);
    if (!file) return;
    for (const el of document.querySelectorAll('[data-get]')) {
      el.href = file.href;
      if (!el.classList.contains('small')) el.textContent = `Install for ${names[which]}`;
    }
    for (const el of document.querySelectorAll('[data-first]')) el.hidden = el.dataset.first !== which;
    for (const el of document.querySelectorAll('[data-for]')) el.hidden = el.dataset.for === which;
  };
  const say = (name) => { const el = document.querySelector('[data-mine]'); if (el) { el.textContent = name; el.hidden = false; } };
  offer(system || 'win');
  if (system) {
    say(`You’re on ${names[system] === 'Mac' ? 'a Mac' : names[system]}`);
    // Windows 11 calls itself Windows 10. Chrome and Edge tell the truth when asked, Firefox does not.
    if (system === 'win') navigator.userAgentData?.getHighEntropyValues?.(['platformVersion']).then((it) => {
      const version = parseInt(it.platformVersion, 10);
      if (version >= 13) say('You’re on Windows 11');
      else if (version > 0) say('You’re on Windows 10. Glyphs needs Windows 11');
    }, () => {});
  }
  // Another system was chosen: its first steps are shown with the download.
  for (const el of document.querySelectorAll('[data-for]')) el.addEventListener('click', () => {
    for (const f of document.querySelectorAll('[data-first]')) f.hidden = f.dataset.first !== el.dataset.for;
  });

  // ---- The accent colour, for the whole page --------------------------------------------------
  const INKS = [
    ['#8b3dff', 'Purple'], ['#5b5bff', 'Indigo'], ['#0a7cff', 'Blue'], ['#00b8d9', 'Cyan'], ['#00b86b', 'Green'],
    ['#ffc400', 'Yellow'], ['#ff4f00', 'Orange'], ['#f5222d', 'Red'], ['#ff5ca8', 'Pink'], ['#e5006d', 'Magenta'],
  ];
  let inkNow = '';
  const setInk = (hex) => {
    inkNow = hex;
    const [r, g, b] = [1, 3, 5].map((i) => { const c = parseInt(hex.slice(i, i + 2), 16) / 255; return c <= 0.04045 ? c / 12.92 : ((c + 0.055) / 1.055) ** 2.4; });
    const dark = 0.2126 * r + 0.7152 * g + 0.0722 * b > 0.179; // black reads better than white above this
    root.style.setProperty('--ink', hex);
    root.style.setProperty('--on-ink', dark ? '#0a0912' : '#ffffff');
    root.classList.toggle('dark-on-ink', dark);
    light?.ink(hex);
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

  // ---- Where the glass cursor is, section by section ----------------------------------------------
  // x and y in parts of the window, size in parts of its shorter side, tilt in turns about x, y and z.
  const WIDE = {
    top: { x: 0.8, y: 0.56, size: 0.88, tilt: [-0.42, -0.5, -0.12], dim: 1, pull: 0.09 },
    demo: { x: 0.065, y: 0.44, size: 0.44, tilt: [0.25, 0.6, 0.1], dim: 0.72 },
    voice: { x: 0.85, y: 0.42, size: 0.5, tilt: [0.35, -0.75, 0.5], dim: 0.5 },
    control: { x: 0.56, y: 0.52, size: 0.74, tilt: [-0.55, 0.65, -0.5], dim: 0.46 },
    colour: { x: 0.5, y: 0.45, size: 0.74, tilt: [-0.3, 0.42, 0.1], dim: 0.94, pull: 0.2 },
    privacy: { x: 0.46, y: 0.6, size: 0.66, tilt: [0.5, -0.6, 0.7], dim: 0.42 },
    start: { x: 0.9, y: 0.3, size: 0.62, tilt: [-0.45, -0.7, 0.2], dim: 0.55 },
    questions: { x: 0.16, y: 0.71, size: 0.42, tilt: [0.35, 0.6, -0.4], dim: 0.42 },
  };
  const NARROW = {
    top: { x: 0.68, y: 0.84, size: 0.7, dim: 0.92 }, demo: { x: 0.06, y: 0.12, size: 0.4 }, voice: { x: 0.86, y: 0.2, size: 0.42 },
    control: { x: 0.8, y: 0.74, size: 0.7 }, colour: { x: 0.5, y: 0.46, size: 0.86 }, privacy: { x: 0.75, y: 0.62, size: 0.74 },
    start: { x: 0.84, y: 0.16, size: 0.6 }, questions: { x: 0.84, y: 0.3, size: 0.56 },
  };
  const near = $('near');
  let handed = null; // while the demo runs, the glass has become its small cursor: () => the place of its tip
  if (near) {
    const parts = Object.keys(WIDE).map((id) => ({ id, el: $(id) }));
    const mix = (a, b, k) => a + (b - a) * k;
    // At the start the glass stands beside the words, or below them, at any size of the window.
    let beside = 0, below = 0;
    const measure = () => {
      const words = document.createRange();
      words.selectNodeContents(document.querySelector('.hero h1'));
      beside = Math.max(...[...words.getClientRects()].map((b) => b.right));
      below = document.querySelector('.hero .under').getBoundingClientRect().bottom + scrollY;
    };
    measure();
    addEventListener('resize', measure);
    document.fonts.ready.then(measure);
    const pose = (time) => {
      const w = innerWidth, h = innerHeight, small = w <= 760, mid = h / 2, side = Math.min(w, h * 1.1);
      const look = (id) => {
        const l = small ? { ...WIDE[id], ...NARROW[id] } : WIDE[id], r = (l.size * side) / 2;
        if (id !== 'top') return l;
        return small ? { ...l, y: Math.max(l.y, (below + r * 0.86) / h) } : { ...l, x: Math.max(l.x, (beside + r * 0.47 + 16) / w) };
      };
      // Each section holds the glass while it fills the window, and passes it on in between.
      let from = parts[0], to = parts[0], k = 0;
      for (let i = 0; i < parts.length; i++) {
        const b = parts[i].el.getBoundingClientRect(), rest = Math.min(b.height, h) / 2;
        if (b.top + rest <= mid) { from = to = parts[i]; k = 0; }
        const next = parts[i + 1]?.el.getBoundingClientRect();
        if (next && b.bottom - rest < mid && next.top + Math.min(next.height, h) / 2 > mid) {
          to = parts[i + 1];
          const a = b.bottom - rest, z = next.top + Math.min(next.height, h) / 2;
          k = (mid - a) / (z - a);
        }
      }
      k = k * k * (3 - 2 * k);
      const a = look(from.id), b = look(to.id), one = (n, d = 0) => mix(a[n] ?? d, b[n] ?? d, k);
      const place = {
        x: one('x') * w + Math.sin(time * 0.5) * 7, y: one('y') * h + Math.sin(time * 0.72) * 11,
        size: one('size') * side, dim: one('dim'), pull: one('pull', 0.05), fade: 1,
        tilt: [0, 1, 2].map((n) => mix(a.tilt[n], b.tilt[n], k) + Math.sin(time * (0.41 + n * 0.13) + n * 2) * 0.07),
      };
      // While the demo is what one looks at, the glass shrinks into its cursor, and lets that take over.
      const tip = (from.id === 'demo' ? k < 0.4 : to.id === 'demo' && k > 0.6) && handed?.();
      near.classList.toggle('front', !!tip);
      if (tip) {
        const x = tip.x + 15, y = tip.y + 15, g = light?.at;
        const there = g && Math.hypot(g.x - x, g.y - y) < 60 && g.size < 90;
        Object.assign(place, { x, y, size: 56, tilt: [0, 0, 0], fade: there ? 0 : 1, pull: 0, rate: 6.5 });
      }
      if (document.querySelector('.night-out')) place.dim *= 0.45;
      return place;
    };
    light = glass.start({ far: $('far'), near, lens: [...document.querySelectorAll('.lens')], pose });
    if (light) { light.ink(inkNow); root.classList.add('liquid'); } else root.classList.add('plain');

    // Things settle into place as they come into view.
    const seen = new IntersectionObserver((all) => {
      let n = 0;
      for (const e of all) if (e.isIntersecting) { e.target.style.setProperty('--late', `${n++ * 0.09}s`); e.target.classList.add('in'); seen.unobserve(e.target); }
    }, { rootMargin: '0px 0px -9% 0px' });
    // What is on the screen already stays there.
    for (const el of document.querySelectorAll('[data-in]')) if (el.getBoundingClientRect().top < innerHeight) el.classList.add('in'); else seen.observe(el);
    root.classList.add('moving');
  }

  // With Windows' animation effects switched off, the browser scrolls in steps. This page glides there too.
  const steps = matchMedia('(prefers-reduced-motion: reduce)');
  let goal = 0, place_ = 0, gliding = 0, before = 0;
  const glide = (now) => {
    const s = Math.min(0.05, (now - before) / 1000 || 0.016);
    before = now;
    // Moved by something else, such as the scroll bar: leave it to them.
    if (Math.abs(scrollY - place_) > 3) { gliding = 0; return; }
    const left = goal - place_;
    place_ = Math.abs(left) < 0.5 ? goal : place_ + left * (1 - Math.exp(-s * 9));
    scrollTo({ top: place_, behavior: 'instant' });
    gliding = place_ === goal ? 0 : requestAnimationFrame(glide);
  };
  const glideTo = (y) => {
    goal = Math.max(0, Math.min(root.scrollHeight - innerHeight, y));
    if (!gliding) { place_ = scrollY; before = 0; gliding = requestAnimationFrame(glide); }
  };
  addEventListener('wheel', (e) => {
    // A touchpad is smooth by itself. Zooming and scrolling sideways stay as they are.
    if (!steps.matches || e.ctrlKey || e.shiftKey || e.defaultPrevented || (e.deltaMode === 0 && Math.abs(e.deltaY) < 60)) return;
    e.preventDefault();
    glideTo((gliding ? goal : scrollY) + e.deltaY * (e.deltaMode === 1 ? 33 : e.deltaMode === 2 ? innerHeight : 1));
  }, { passive: false });
  document.addEventListener('click', (e) => {
    const a = e.target.closest('a[href*="#"]'), to = a && a.pathname === location.pathname && a.hash && document.querySelector(a.hash);
    if (!to || !steps.matches || e.ctrlKey || e.metaKey || e.shiftKey || e.button) return;
    e.preventDefault();
    history.pushState(null, '', a.hash);
    glideTo(scrollY + to.getBoundingClientRect().top - parseFloat(getComputedStyle(root).scrollPaddingTop) - parseFloat(getComputedStyle(to).scrollMarginTop));
    to.tabIndex = -1;
    to.focus({ preventScroll: true });
  });

  if (matchMedia('(hover: hover)').matches) {
    for (const el of document.querySelectorAll('.sheet')) {
      el.addEventListener('pointermove', (e) => {
        const b = el.getBoundingClientRect();
        el.style.setProperty('--mx', `${e.clientX - b.left}px`);
        el.style.setProperty('--my', `${e.clientY - b.top}px`);
      }, { passive: true });
    }
    // One light that glides between the links.
    const links = document.querySelector('.nav nav'), spot = document.createElement('i');
    links.prepend(spot);
    links.addEventListener('pointerover', (e) => {
      const a = e.target.closest('a');
      if (!a) return;
      const first = !spot.classList.contains('on');
      if (first) spot.style.transition = 'opacity 0.25s';
      spot.style.translate = `${a.offsetLeft}px 0`;
      spot.style.width = `${a.offsetWidth}px`;
      if (first) { void spot.offsetWidth; spot.style.transition = ''; }
      spot.classList.add('on');
    });
    links.addEventListener('pointerleave', () => spot.classList.remove('on'));
  }

  const scene = $('demo');
  if (scene) {
    // ---- The demo -----------------------------------------------------------------------------
    const desk = $('desk'), space = $('space'), pointer = $('pointer'), label = $('label'), panel = $('panel');
    const said = $('said'), status = $('status'), ask = $('ask'), chips = $('chips'), stop = $('stop'), hint = $('hint'), note = $('note'), glow = $('glow');
    const ink = space.querySelector('.ink');
    let run = 0, played = false, at = { x: 0, y: 0 };

    const over = new Error('over');
    const wait = (ms, mine) => new Promise((go, no) => setTimeout(() => (mine === run ? go() : no(over)), ms));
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
      const from = { ...at }, far = Math.hypot(to.x - from.x, to.y - from.y), ms = 520 + far * 0.95;
      const bend = { x: (from.x + to.x) / 2 - (to.y - from.y) * 0.18, y: (from.y + to.y) / 2 + (to.x - from.x) * 0.18 };
      const t0 = performance.now();
      const step = (now) => {
        if (mine !== run) return no(over);
        const t = Math.min(1, Math.max(0, (now - t0) / ms)), e = t < 0.5 ? 8 * t ** 4 : 1 - (-2 * t + 2) ** 4 / 2, u = 1 - e;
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
      light?.go();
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
      handed = null;
      clear();
      show('dark');
      light?.go();
    }
    const tip = () => { const d = desk.getBoundingClientRect(); return { x: d.left + at.x, y: d.top + at.y }; };
    function begin() {
      if (played) return;
      played = true;
      const b = panel.getBoundingClientRect(), d = desk.getBoundingClientRect();
      put(b.left - d.left + b.width * 0.8, b.top - d.top + 30);
      handed = tip;
      light?.go();
      void start('dark', 900);
    }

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
        if (!pointer.classList.contains('shown')) { label.textContent = ''; put(b.left - d.left + b.width * 0.8, b.top - d.top + 30); pointer.classList.add('shown'); }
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

    new IntersectionObserver((all) => {
      const e = all.at(-1);
      if (e.intersectionRatio >= 0.6) begin();
      else if (!e.isIntersecting && played) rewind();
    }, { threshold: [0, 0.6] }).observe($('screen'));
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
      raf = requestAnimationFrame(ripple);
    };
    const down = () => {
      if (held) return;
      held = true;
      key.classList.add('held');
      heard.classList.add('on');
      light?.ripple(1);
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
      light?.ripple(0);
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
