/**
 * What the program in Rust sees and hears on Windows: node test/ci/senses.mjs <glyphs-panel.exe> <see|hear> [cable]
 * With "cable" there is a sound cable that leads from the loudspeaker to the microphone.
 */
import { execFileSync, spawn } from 'node:child_process';
import { existsSync, mkdirSync, writeFileSync } from 'node:fs';
import { createInterface } from 'node:readline';

const [program, what, cable] = process.argv.slice(2), wait = (ms) => new Promise((r) => setTimeout(r, ms));
const ps = (script) => execFileSync('powershell', ['-NoProfile', '-Command', script], { encoding: 'utf8' }).trim();
mkdirSync('shots', { recursive: true });
let bad = 0;
const check = (name, ok, more = '') => { if (!ok) bad++; console.log(ok ? 'ok  ' : 'BAD ', name, typeof more === 'string' ? more : JSON.stringify(more)); };

function open(args, env = {}) {
  const p = spawn(program, args, { stdio: ['pipe', 'pipe', 'inherit'], env: { ...process.env, ...env } }), waiting = new Map(), events = [];
  let id = 0;
  createInterface({ input: p.stdout }).on('line', (l) => {
    const m = JSON.parse(l);
    if (m.id) { waiting.get(m.id)?.(m); waiting.delete(m.id); } else events.push({ ...m, at: Date.now() });
  });
  p.on('exit', (code) => { for (const w of waiting.values()) w({ error: `ended with ${code}` }); });
  return {
    events,
    ask: (t, o = {}) => new Promise((done, failed) => { waiting.set(++id, (m) => (m.error ? failed(new Error(m.error)) : done(m.value))); p.stdin.write(`${JSON.stringify({ ...o, id, t })}\n`); }),
    until: async (t, ms = 9000, from = 0) => { for (const end = Date.now() + ms; Date.now() < end; await wait(20)) { const e = events.find((e) => e.t === t && e.at >= from); if (e) return e; } return null; },
    use: () => ps(`$c=(Get-CimInstance Win32_PerfRawData_PerfProc_Process -Filter 'IDProcess=${p.pid}'); $q=Get-Process -Id ${p.pid}; '{0:N1} MB in memory, {1:N1} MB reserved, {2:N2} s of processor' -f ($c.WorkingSetPrivate/1MB),($q.PrivateMemorySize64/1MB),$q.CPU`),
    end: () => new Promise((r) => { p.once('exit', r); p.stdin.end(); setTimeout(() => p.kill(), 3000).unref(); }),
  };
}
const timed = async (f) => { const t = performance.now(), v = await f(); return [v, Math.round(performance.now() - t)]; };

if (what === 'see') {
  const [w, h] = ps('Add-Type -A System.Windows.Forms; $b=[Windows.Forms.Screen]::PrimaryScreen.Bounds; "$($b.Width) $($b.Height)"').split(' ').map(Number);
  console.log(`${w}x${h}`, ps('(Get-CimInstance Win32_VideoController).Name -join ", "'));
  const all = { x: 0, y: 0, width: 1, height: 1 }, frame = { width: 1280, height: Math.round(1280 * h / w) };
  /** A window for a moment: `how` is more of its settings. */
  const show = (colour, size, how = '') => spawn('powershell', ['-NoProfile', '-Command', `Add-Type -A System.Windows.Forms,System.Drawing; $f=New-Object Windows.Forms.Form -Property @{FormBorderStyle='None';StartPosition='Manual';Left=200;Top=200;Width=${size};Height=${size};BackColor='${colour}';TopMost=$true;ShowInTaskbar=$false}; ${how} $f.Show(); [Console]::WriteLine('there'); for($i=0;$i -lt 400;$i++){[Windows.Forms.Application]::DoEvents(); Start-Sleep -m 10}`], { stdio: ['ignore', 'pipe', 'inherit'] });
  const there = (p) => new Promise((r) => p.stdout.once('data', r));
  for (const mode of ['', 'plain']) {
    console.log(`\n${mode || 'the best way'}`);
    const eyes = open(['see'], { GLYPHS_EYES: mode });
    const [, ready] = await timed(() => eyes.ask('start', { area: { x: 0, y: 0, width: w, height: h } }));
    const [first, took] = await timed(() => eyes.ask('grab', { region: all, frame, hide: [], quality: 0.92 }));
    writeFileSync(`shots/seen${mode}.jpg`, Buffer.from(first.jpeg, 'base64'));
    check('a picture', first.width === 1280 && first.jpeg.startsWith('/9j/'), `open after ${ready} ms, picture after ${took} ms, ${Math.round(first.jpeg.length * 0.75 / 1024)} KB`);
    const [, exact] = await timed(() => eyes.ask('grab', { region: { x: 0, y: 0, width: 1280 / w, height: 800 / h }, frame: { width: 1280, height: 800 }, hide: [], quality: 0.92, passing: true }));
    console.log(`one as it is: ${exact} ms`, eyes.use());
    const [still, stillMs] = await timed(() => eyes.ask('settle', { since: Date.now(), quietMs: 100, maxMs: 900 }));
    check('nothing happens', still === false && stillMs < 500, `${stillMs} ms`);
    const middle = { fx: 400 / w, fy: 400 / h };
    check('nothing has drifted', await eyes.ask('drift', middle) === 0);
    const since = Date.now(), red = show('Red', 500);
    const [reacted, ms] = await timed(() => eyes.ask('settle', { since, quietMs: 120, maxMs: 9000, big: true }).then(async (r) => r || (await there(red), eyes.ask('settle', { since, quietMs: 120, maxMs: 3000, big: true }))));
    check('a window opens', reacted === true, `${ms} ms`);
    check('a spot has changed', await eyes.ask('drift', middle) > 0.9);
    const spot = { x: 300 / w, y: 300 / h, width: 100 / w, height: 100 / h }, colour = async (hide = []) => {
      const { jpeg } = await eyes.ask('grab', { region: spot, frame: { width: 50, height: 50 }, hide, quality: 0.92 });
      writeFileSync('shots/spot.jpg', Buffer.from(jpeg, 'base64'));
      return ps(`Add-Type -A System.Drawing; $b=New-Object Drawing.Bitmap "$PWD\\shots\\spot.jpg"; $c=$b.GetPixel(25,25); "$($c.R) $($c.G) $($c.B)"; $b.Dispose()`).split(' ').map(Number);
    };
    const [r, g, b] = await colour();
    check('its colour is right', r > 240 && g < 15 && b < 15, [r, g, b]);
    const dark = await colour([{ x: 200 / w, y: 200 / h, width: 500 / w, height: 500 / h }]);
    check('a private window is black', dark.every((v) => v < 4), dark);
    red.kill();
    await wait(400);
    // A see-through window has to be in the picture, and one that is kept out of recordings must not be.
    const pale = show('Lime', 500, '$f.Opacity=0.99;');
    await there(pale); await wait(500);
    check('see-through windows are seen', (await colour())[1] > 200, await colour());
    pale.kill(); await wait(400);
    const secret = show('Blue', 500, `Add-Type -Name W -Namespace U -MemberDefinition '[DllImport("user32.dll")] public static extern bool SetWindowDisplayAffinity(System.IntPtr h, uint a);'; [void][U.W]::SetWindowDisplayAffinity($f.Handle, 0x11);`.replaceAll('"', '\\"'));
    await there(secret); await wait(500);
    const hidden = await colour();
    check('our own windows are not', !(hidden[2] > 200 && hidden[0] < 60), hidden);
    secret.kill();
    await wait(5000);
    console.log('five seconds later:', eyes.use());
    await eyes.ask('stop');
    console.log('stopped:', eyes.use());
    check('it says that it is closed', await eyes.ask('grab', {}).then(() => false, (e) => /not running/.test(e.message)));
    await eyes.end();
  }
} else {
  const voice = 'shots/say.wav';
  if (!existsSync(voice)) ps(`Add-Type -A System.Speech; $s=New-Object System.Speech.Synthesis.SpeechSynthesizer; $s.SetOutputToWaveFile("$PWD\\${voice}", (New-Object System.Speech.AudioFormat.SpeechAudioFormatInfo(48000,'Sixteen','Mono'))); $t=New-Object System.Speech.Synthesis.PromptBuilder; $t.AppendBreak([TimeSpan]::FromSeconds(1)); $t.AppendText('Hey Glyphs, wake up.'); $t.AppendBreak([TimeSpan]::FromSeconds(3)); $s.Speak($t); $s.Dispose()`);
  const length = (wav) => (Buffer.from(wav, 'base64').length - 44) / 32000, o = { deviceId: '', captions: true, noise: true };
  const file = open(['hear', voice]);
  await file.ask('start', o);
  await wait(3300);
  const clip = await file.ask('finish');
  writeFileSync('shots/heard.wav', Buffer.from(clip.wav, 'base64'));
  check('a recording', clip.seconds > 3 && clip.loud > 0.02 && Math.abs(length(clip.wav) - clip.seconds) < 0.1, { ...clip, wav: '' });
  check('it notices the pause', Boolean(clip.pause) && file.events.some((e) => e.t === 'paused'));
  check('captions', file.events.some((e) => e.t === 'so-far' && e.whole));
  check('how loud it is', file.events.filter((e) => e.t === 'level').some((e) => e.value > 0.2));
  check('it waits', await file.ask('attend', o) === true);
  const heard = await file.until('heard');
  check('it hears its name', heard && length(heard.head) > 1 && length(heard.head) < 2.3, heard && `${length(heard.head)} s`);
  if (heard) writeFileSync('shots/called.wav', Buffer.from(heard.head, 'base64'));
  check('it was stirred', file.events.some((e) => e.t === 'stir' && e.on));
  // Held while it waits: what was said just before counts as well.
  const [, quick] = await timed(() => file.ask('start', o));
  check('the key takes over at once', quick < 60, `${quick} ms`);
  await file.ask('cancel');
  check('nothing to finish', await file.ask('finish').then(() => false, () => true));
  console.log('with a file:', file.use());
  await file.end();

  const real = open(['hear']);
  const inputs = await real.ask('inputs');
  console.log('microphones:', inputs.map((i) => i.name).join(', ') || 'none');
  if (!cable) {
    check('without a microphone it says so', await real.ask('start', o).then(() => 'opened', (e) => e.message).then((m) => /^NotFoundError/.test(m) || m), '');
    await real.ask('speak', { text: 'Hello', rate: 1, rings: 0 });
    check('without a loudspeaker speaking ends', Boolean(await real.until('speaking')));
  } else {
    // What it plays comes back through the cable.
    await real.ask('start', { ...o, noise: false });
    const from = Date.now();
    await real.ask('speak', { text: 'This is the voice of Windows.', rate: 1.05, rings: 1 });
    for (let i = 0; i < 400 && !real.events.some((e) => e.t === 'speaking' && !e.on); i++) await wait(20);
    const spoke = Date.now() - from, c = await real.ask('finish');
    writeFileSync('shots/cable.wav', Buffer.from(c.wav, 'base64'));
    check('it rings, speaks and hears it', c.loud > 0.02 && spoke > 2000 && spoke < 7900, { spoke, loud: c.loud, seconds: c.seconds });
    const tone = Buffer.alloc(24000 * 2);
    for (let i = 0; i < 24000; i++) tone.writeInt16LE(Math.round(Math.sin(i / 24000 * 440 * 2 * Math.PI) * 9000), i * 2);
    await real.ask('start', { ...o, noise: false });
    const t = Date.now();
    await real.ask('play', { n: 1, pcm: tone.toString('base64') });
    await wait(300);
    await real.ask('play', { n: 1, pcm: tone.toString('base64'), last: true });
    let off; while (!(off = real.events.find((e) => e.t === 'speaking' && !e.on && e.at > t)) && Date.now() - t < 6000) await wait(20);
    check('two seconds of sound without a gap', off && off.at - t > 1900 && off.at - t < 2700, off && `${off.at - t} ms`);
    const both = await real.ask('finish'), w = Buffer.from(both.wav, 'base64');
    let turns = 0, on = 0;
    for (let i = 46; i + 1 < w.length; i += 2) { const a = w.readInt16LE(i - 2), b = w.readInt16LE(i); if (Math.abs(b) > 600) on++; if (a <= 0 && b > 0 && on) turns++; }
    check('and at the right height', turns > 800 && turns < 1000, `${turns} of 880`);
    const h = Date.now();
    await real.ask('play', { n: 2, pcm: Buffer.concat([tone, tone, tone]).toString('base64'), last: true });
    await wait(300);
    await real.ask('hush');
    check('it falls silent when told to', Boolean(await real.until('speaking', 500, h + 250)));
    await real.ask('attend', o);
    await wait(4000);
    check('no false alarm in silence', !real.events.some((e) => e.t === 'deaf' && e.at > h), '');
    const before = real.use();
    await wait(10000);
    console.log('waiting:', before, '| ten seconds later:', real.use());
  }
  await real.end();
}
console.log(bad ? `\n${bad} BAD` : '\nALL GOOD');
process.exit(bad ? 1 : 0);
