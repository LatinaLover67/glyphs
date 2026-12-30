/**
 * Has the helper in Blood and the processes it stands in for do the same work, side by side:
 * whether they say the same, how long they take, and how much memory they need.
 * Runs in Electron on Windows, next to the test window and a web page with many controls.
 */
import { app } from 'electron';
import { execFileSync, spawn } from 'node:child_process';
import { mkdtempSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { startHelper, type Helper } from '../../src/services/native/helper.ts';
import type { WindowInfo } from '../../src/services/input/driver.ts';
import type { UiSnapshot } from '../../src/services/ui-tree/types.ts';

const root = join(__dirname, '..'), HELPER = join(root, 'dist', 'helper.exe'), KINDS = ['node', 'blood'] as const, SERVICE = { read: 'Accessibility reader', act: 'Input control' } as const;
type Kind = (typeof KINDS)[number];
type Job = keyof typeof SERVICE;
const sleep = (ms: number): Promise<void> => new Promise((ok) => setTimeout(ok, ms));
const shell = (script: string): string => execFileSync('powershell', ['-NoProfile', '-Command', script], { encoding: 'utf8' }).trim();
const median = (list: number[]): number => list.toSorted((a, b) => a - b)[list.length >> 1]!;
const ms = (n: number): string => `${n < 10 ? n.toFixed(2) : n.toFixed(0)} ms`;
let bad = 0;
const check = (what: string, ok: boolean, more = ''): void => {
  console.log(`${ok ? 'same' : 'DIFFERENT'}: ${what}${more}`);
  if (!ok) bad++;
};

interface Asking { ask: <T>(m: object) => Promise<T>; tell: (m: object) => void; helper: Helper; started: number; pid: number }
let seq = 0;
async function open(kind: Kind, job: Job, path = HELPER): Promise<Asking> {
  if (kind === 'node') process.env.GLYPHS_HELPER = 'node';
  else delete process.env.GLYPHS_HELPER;
  const waiting = new Map<number, (v: unknown) => void>(), begun = performance.now();
  const helper = startHelper({ job, path, hostPath: join(root, 'dist', job === 'read' ? 'ui-host.cjs' : 'input-host.cjs'), args: [String(process.pid)], serviceName: SERVICE[job] });
  helper.onMessage((m) => {
    const { id, value, ok, message } = m as { id?: number; value?: unknown; ok?: boolean; message?: string };
    if (id === undefined) return;
    waiting.get(id)?.(ok === false ? `failed: ${message}` : value);
    waiting.delete(id);
  });
  helper.onExit((code) => console.log(kind, job, 'ended', code));
  const ask = <T>(m: object): Promise<T> => new Promise((resolve, reject) => {
    const id = ++seq, timer = setTimeout(() => reject(new Error(`${kind} did not answer ${JSON.stringify(m)}`)), 15_000);
    waiting.set(id, (v) => { clearTimeout(timer); resolve(v as T); });
    helper.post({ ...m, id });
  });
  await ask(job === 'read' ? { t: 'focused' } : { t: 'cursor' });
  const started = performance.now() - begun;
  const pid = kind === 'node' ? app.getAppMetrics().find((p) => p.serviceName === SERVICE[job] || p.name === SERVICE[job])!.pid : Number(shell(`(Get-CimInstance Win32_Process -Filter "ParentProcessId=${process.pid} and Name='helper.exe'" | Where-Object CommandLine -Match '${job}$' | Select-Object -First 1).ProcessId`));
  // The backup would do the same work and look like a success.
  if (!pid && path === HELPER) throw new Error(`The ${job} helper in Blood did not start.`);
  return { ask, tell: (m) => helper.post(m), helper, started, pid };
}
/** Megabytes of its own, all that is in memory, and seconds of the processor. */
const usage = (pid: number): number[] => shell(`$p = Get-Process -Id ${pid}; [Math]::Round($p.PrivateMemorySize64 / 1MB, 1), [Math]::Round($p.WorkingSet64 / 1MB, 1), $p.TotalProcessorTime.TotalSeconds`).split(/\s+/).map(Number);

async function main(): Promise<void> {
  const page = join(mkdtempSync(join(tmpdir(), 'page-')), 'many.html');
  writeFileSync(page, `<title>Many controls</title><body style="font:14px sans-serif">${Array.from({ length: 180 }, (_, i) => `<button>Button ${i}</button> <a href="#${i}">Link é ${i}</a> <input value="text ${i}" aria-label="Field ${i}" size=6> <input type=checkbox ${i % 2 ? 'checked' : ''} aria-label="Box ${i}">`).join(' ')}<input type=password value=secret aria-label=Secret>`);
  const edge = spawn('C:/Program Files (x86)/Microsoft/Edge/Application/msedge.exe', ['--force-renderer-accessibility', '--no-first-run', '--no-default-browser-check', `--user-data-dir=${mkdtempSync(join(tmpdir(), 'edge-'))}`, '--window-position=40,40', '--window-size=1300,900', `--app=file:///${page.replaceAll('\\', '/')}`], { stdio: 'ignore' });
  await sleep(9000);
  const bench = spawn('powershell', ['-NoProfile', '-ExecutionPolicy', 'Bypass', '-File', join(root, 'test', 'e2e', 'target.ps1')], { stdio: ['pipe', 'pipe', 'ignore'] });
  await new Promise<void>((ok) => bench.stdout.once('data', () => ok()));
  await sleep(1500);
  try {
    const act = { node: await open('node', 'act'), blood: await open('blood', 'act') }, read = { node: await open('node', 'read'), blood: await open('blood', 'read') };
    const windows = { node: await act.node.ask<WindowInfo[]>({ t: 'windows' }), blood: await act.blood.ask<WindowInfo[]>({ t: 'windows' }) };
    check(`${windows.node.length} windows`, JSON.stringify(windows.node) === JSON.stringify(windows.blood), windows.node.map((w) => `\n   ${JSON.stringify(w)}\n   ${JSON.stringify(windows.blood.find((b) => b.id === w.id))}`).join('').slice(0, 1800));
    check('the pointer', JSON.stringify(await act.node.ask({ t: 'cursor' })) === JSON.stringify(await act.blood.ask({ t: 'cursor' })));

    const speed: Record<string, Record<Kind, number>> = {};
    const time = async (what: string, run: (k: Kind) => Promise<unknown>, times = 15): Promise<void> => {
      const took: Record<Kind, number[]> = { node: [], blood: [] };
      for (let i = 0; i < times; i++) for (const k of i % 2 ? KINDS : KINDS.toReversed()) { const t = performance.now(); await run(k); took[k].push(performance.now() - t); }
      speed[what] = { node: median(took.node), blood: median(took.blood) };
    };
    await time('list the windows', (k) => act[k].ask({ t: 'windows' }));
    await time('ask where the pointer is', (k) => act[k].ask({ t: 'cursor' }), 60);
    for (const w of windows.node.filter((x) => /Many controls|Glyphs test bench/.test(x.title))) {
      const got = {} as Record<Kind, UiSnapshot>;
      for (const k of KINDS) for (let i = 0; i < 3; i++) got[k] = await read[k].ask<UiSnapshot>({ t: 'read', window: { id: w.id, pid: w.pid, title: w.title, bounds: w.bounds }, limit: 300 });
      const a = got.node.elements.map((e) => JSON.stringify(e)), b = got.blood.elements.map((e) => JSON.stringify(e)), first = a.findIndex((x, i) => x !== b[i]);
      check(`${a.length} controls of "${w.title}"${got.node.truncated ? ', cut short' : ''}`, a.length > 5 && a.length === b.length && first < 0 && got.node.truncated === got.blood.truncated, first < 0 ? '' : ` (${b.length})\n   ${a[first]}\n   ${b[first]}`);
      if (JSON.stringify(got.blood).includes('"secret":true')) console.log('   a password field says', got.blood.elements.filter((e) => e.secret).map((e) => JSON.stringify(e.value)).join(' '));
      await time(`read "${w.title}"`, (k) => read[k].ask({ t: 'read', window: { id: w.id, pid: w.pid, title: w.title, bounds: w.bounds }, limit: 300 }));
    }
    let points = 0, unlike = '';
    for (let y = 60; y < 1000; y += 85) for (let x = 50; x < 1700; x += 170) {
      const [a, b] = [await read.node.ask({ t: 'at', x, y }), await read.blood.ask({ t: 'at', x, y })].map((v) => JSON.stringify(v ?? null));
      points++;
      if (a !== b) unlike ||= `\n   ${x}, ${y}\n   ${a}\n   ${b}`;
    }
    check(`what is at ${points} points`, !unlike, unlike);
    await time('ask what is at a point', (k) => read[k].ask({ t: 'at', x: 700, y: 610 }));
    const focus = [await read.node.ask({ t: 'focused' }), await read.blood.ask({ t: 'focused' })].map((v) => JSON.stringify(v ?? null));
    check('what has the focus', focus[0] === focus[1], ` ${focus.join(' ')}`);
    await time('ask what has the focus', (k) => read[k].ask({ t: 'focused' }));

    console.log('\n                                 old        Blood');
    const row = (what: string, a: string, b: string): void => console.log(what.padEnd(30), a.padStart(9), b.padStart(12));
    row('mouse: until it answers', ms(act.node.started), ms(act.blood.started));
    row('controls: until it answers', ms(read.node.started), ms(read.blood.started));
    for (const [what, v] of Object.entries(speed)) row(what, ms(v.node), ms(v.blood));
    for (const [name, h] of [['mouse', act], ['controls', read]] as const) {
      const a = usage(h.node.pid), b = usage(h.blood.pid);
      row(`${name}: memory of its own`, `${a[0]} MB`, `${b[0]} MB`);
      row(`${name}: with what is shared`, `${a[1]} MB`, `${b[1]} MB`);
      row(`${name}: processor so far`, `${a[2]!.toFixed(2)} s`, `${b[2]!.toFixed(2)} s`);
    }
    // Whatever is not given back piles up.
    const before = usage(read.blood.pid)[0]!, bench1 = windows.node.find((w) => w.title === 'Glyphs test bench')!;
    for (let i = 0; i < 2000; i++) await read.blood.ask(i % 2 ? { t: 'at', x: 700, y: 610 } : { t: 'focused' });
    for (let i = 0; i < 60; i++) await read.blood.ask({ t: 'read', window: { id: bench1.id }, limit: 300 });
    for (let i = 0; i < 3000; i++) await act.blood.ask({ t: 'windows' });
    const after = usage(read.blood.pid)[0]!, hands = usage(act.blood.pid)[0]!;
    console.log(`after 5060 more questions: controls ${before} -> ${after} MB, mouse ${hands} MB`);
    if (after > before + 2 || hands > 6) { console.log('IT GROWS'); bad++; }
    // Watching for the user, which it does during a task.
    for (const k of KINDS) act[k].tell({ t: 'arm' });
    await sleep(500);
    const from = KINDS.map((k) => usage(act[k].pid)[2]!), begun = Date.now();
    await sleep(8000);
    const used = KINDS.map((k, i) => ((usage(act[k].pid)[2]! - from[i]!) / ((Date.now() - begun) / 1000)) * 100);
    row('while it watches', `${used[0]!.toFixed(1)} %`, `${used[1]!.toFixed(1)} %`);
    for (const k of KINDS) act[k].tell({ t: 'sleep' });
    console.log('\nscaling of the screen, 2 is right:', shell(`Add-Type -TypeDefinition 'using System; using System.Runtime.InteropServices; public static class D { [DllImport("shcore.dll")] public static extern int GetProcessDpiAwareness(IntPtr p, out int v); }'; $v = 0; [void][D]::GetProcessDpiAwareness((Get-Process -Id ${act.blood.pid}).Handle, [ref]$v); $v`));
    // Without the app nobody is left to stop it.
    for (const k of KINDS) { act[k].helper.kill(); read[k].helper.kill(); }
    const lost = spawn(join(root, 'dist', 'helper.exe'), ['act'], { stdio: ['pipe', 'pipe', 'ignore'] });
    await new Promise<void>((ok) => lost.stdout.once('data', () => ok()));
    lost.stdin.write('{"t":"arm"}\nnonsense\n');
    await sleep(300);
    const gone = new Promise<string>((ok) => { lost.once('exit', (c) => ok(`ended with ${c}`)); setTimeout(() => ok('STILL THERE'), 3000); });
    lost.stdin.end();
    console.log('when the app is gone, it', await gone);
    if ((await gone) !== 'ended with 0') bad++;
    // A file that is no program. Then one that dies while it works. Both times the old one goes on.
    const broken = join(mkdtempSync(join(tmpdir(), 'broken-')), 'helper.exe');
    writeFileSync(broken, 'this is no program');
    const second = await open('blood', 'read', broken);
    check('a damaged file is made up for', Array.isArray((await second.ask<UiSnapshot>({ t: 'read', window: { id: windows.node[0]!.id }, limit: 5 })).elements));
    second.helper.kill();
    const dying = await open('blood', 'act');
    const heard = new Promise<string>((ok) => { dying.helper.onExit(() => ok('is told')); setTimeout(() => ok('IS NOT TOLD'), 4000); });
    process.kill(dying.pid);
    console.log('the app', await heard, 'that it died');
    if ((await heard) !== 'is told') bad++;
    const next = await open('blood', 'act', `${HELPER}\\..\\helper.exe`);
    check('the next one is the old one, and works', !next.pid && typeof (await next.ask<{ x: number }>({ t: 'cursor' })).x === 'number');
    next.helper.kill();
  } finally {
    bench.kill();
    edge.kill();
  }
}
app.disableHardwareAcceleration();
void app.whenReady().then(main).then(() => app.exit(bad ? 1 : 0), (e: unknown) => { console.log(e); app.exit(1); });
