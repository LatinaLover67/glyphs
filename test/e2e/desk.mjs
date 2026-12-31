/** What differs between the systems for test/e2e/whole.mjs: the person at the desk, and the window that Glyphs works in. */
import { execFileSync, spawn } from 'node:child_process';
import { existsSync, readFileSync, readdirSync } from 'node:fs';
import { basename, resolve } from 'node:path';

export const windows = process.platform === 'win32', mac = process.platform === 'darwin', linux = process.platform === 'linux';
/** Set by test/ci/wayland.sh. */
export const wayland = linux && process.env.DESK;

export function lines(child, on) {
  let rest = '';
  child.stdout.setEncoding('utf8').on('data', (d) => {
    const all = (rest + d).split(/\r?\n/);
    rest = all.pop();
    all.filter(Boolean).forEach(on);
  });
}

/** Swift needs a moment to build, so a Mac has both of them made before: swiftc -O -o test/e2e/output/<name> … */
const made = (name) => `test/e2e/output/${name}`;
const POWERSHELL = ['-NoProfile', '-NonInteractive', '-ExecutionPolicy', 'Bypass'];

export function openBench() {
  if (windows) return spawn('powershell.exe', ['-NoProfile', '-NonInteractive', '-STA', '-Command', readFileSync('test/e2e/target.ps1', 'utf8')], { windowsHide: true, stdio: ['ignore', 'pipe', 'inherit'] });
  if (mac) return spawn(made('bench'), [], { stdio: ['ignore', 'pipe', 'inherit'] });
  return spawn('python3', ['test/e2e/target.py'], { stdio: ['ignore', 'pipe', 'ignore'] });
}

const run = (program, args, more = {}) => execFileSync(program, args, { encoding: 'utf8', maxBuffer: 1e9, timeout: 20_000, ...more });
const magick = () => (magick.is ??= ['magick', 'convert'].find((p) => { try { run(p, ['-version']); return true; } catch { return false; } }));

/** The size, the magenta square (its middle and how many pixels), how many are orange and how many are not black. */
function look(path) {
  const [w, h] = run(magick(), [path, '-format', '%w %h', 'info:']).trim().split(' ').map(Number);
  const p = execFileSync(magick(), [path, '-depth', '8', 'rgb:-'], { maxBuffer: 1e9 });
  let sx = 0, sy = 0, n = 0, orange = 0, lit = 0;
  for (let i = 0, at = 0; i < p.length; i += 3, at++) {
    const r = p[i], g = p[i + 1], b = p[i + 2];
    if (r > 185 && g < 60 && b > 115 && b < 180) { sx += at % w; sy += Math.floor(at / w); n++; }
    if (r > 230 && g > 50 && g < 110 && b < 50) orange++;
    if (r + g + b > 30) lit++;
  }
  return { w, h, x: sx / (n || 1), y: sy / (n || 1), n, orange, lit };
}

function shot(path) {
  if (mac) run('screencapture', ['-x', '-t', 'jpg', path]);
  else if (!wayland) run('import', ['-window', 'root', '-quality', '88', path]);
  else {
    run('bash', ['test/ci/shoot.sh', '/tmp/desk.png']);
    if (!existsSync('/tmp/desk.png')) throw new Error(`no picture of the desktop: ${readFileSync('/tmp/shoot.txt', 'utf8').slice(0, 400)}`);
    if (readFileSync('/tmp/desk.png').toString('latin1', 1, 4) !== 'PNG') throw new Error(`no picture of the desktop: ${readFileSync('/tmp/desk.png', 'latin1').slice(0, 300)}`);
    run(magick(), ['/tmp/desk.png', '-quality', '88', path]);
  }
}

const programs = () => run('ps', ['-axo', 'pid=,ppid=,rss=,args=']).split('\n').map((l) => /^\s*(\d+)\s+(\d+)\s+(\d+)\s+(.*)$/.exec(l)).filter(Boolean).map(([, pid, up, rss, args]) => ({ pid: +pid, up: +up, rss: +rss, args }));
/** What it has for itself alone, in MB. A Mac only says what it shares as well. */
const own = (p) => {
  if (mac) return p.rss / 1024;
  try { return [...readFileSync(`/proc/${p.pid}/smaps_rollup`, 'utf8').matchAll(/^Private_\w+:\s+(\d+)/gm)].reduce((n, m) => n + +m[1], 0) / 1024; } catch { return 0; }
};
/** Glyphs and all that it has started. */
function family(pid) {
  const all = programs(), ours = all.filter((p) => p.pid === pid);
  for (const p of ours) ours.push(...all.filter((c) => c.up === p.pid));
  return ours;
}
const part = (p) => /glyphs\S* +(\w+)/i.exec(p.args)?.[1] ?? basename(p.args.split(' ')[0]);

/** Answers one request after the other. `program` is the one that is tried out. */
export async function person(name) {
  const program = resolve(name);
  const child = windows ? spawn('powershell.exe', [...POWERSHELL, '-File', 'test/e2e/person.ps1'], { stdio: ['pipe', 'pipe', 'inherit'] })
    : mac ? spawn(made('person'), [], { stdio: ['pipe', 'pipe', 'inherit'] })
    : spawn('python3', ['test/e2e/person.py'], { stdio: ['pipe', 'pipe', 'inherit'] });
  const answers = [];
  lines(child, (l) => answers.shift()?.(JSON.parse(l)));
  const next = () => new Promise((ok, no) => answers.push((v) => (v?.error ? no(new Error(v.error)) : ok(v))));
  await next();
  const say = (what) => { const a = next(); child.stdin.write(`${what}\n`); return a; };
  const ask = async (line) => {
    const [, what, more = ''] = /^(\w+) ?(.*)$/.exec(line);
    if (windows) return say(what === 'key' ? `key ${{ escape: 27, shift: 135 }[more]}` : line);
    if (what === 'look' && !mac) return look(more);
    if (what === 'shot') return shot(more);
    if (what === 'pointer') return run('gdbus', ['call', '--session', '--dest', 'org.gnome.Shell', '--object-path', '/org/gnome/Shell', '--method', 'org.gnome.Shell.Eval', more === 'end' ? 'global.trace.join("  ;  ")' : `global.trace = []; const {GLib} = imports.gi; GLib.timeout_add(0, 8, () => { const [x, y, m] = global.get_pointer(), a = global.stage.get_actor_at_pos(1, x, y); let w = a; while (w && !w.meta_window) w = w.get_parent(); const s = [x, y, m & 256, a, w?.meta_window?.title].join(' '); if (s !== global.last) global.trace.push(global.last = s); return global.trace.length < 60; }); 1`]);
    if (what === 'size') {
      const all = family(+more).map((p) => [part(p), own(p)]);
      return { all: +all.reduce((n, a) => n + a[1], 0).toFixed(1), each: all.map(([n, mb]) => `${n} ${mb.toFixed(1)}`) };
    }
    if (what === 'end') {
      const some = programs().filter((p) => p.args.startsWith(program) && part(p) === more);
      for (const p of some) process.kill(p.pid, 'SIGKILL');
      return some.length;
    }
    return say(line);
  };
  return Object.assign(ask, { kill: () => child.kill() });
}
