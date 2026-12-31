// Stands in for the program in Rust in the unit tests.
import { createInterface } from 'node:readline';

const [what] = process.argv.slice(2), tell = (o) => console.log(JSON.stringify(o));
if (process.env.FAKE_RUST === 'dead') process.exit(1);
tell({ t: 'ready' });
let armed = false;
/** The helper that has the mouse and the keyboard. */
const act = (id, t, o) => {
  if (t === 'arm' || t === 'disarm') armed = t === 'arm';
  if (!id) return;
  const no = (code, message, typed) => tell({ t: 'result', id, ok: false, code, message, typed });
  if (t === 'op') {
    if (!armed) return no('disarmed', 'Not allowed.');
    if (o.op.kind === 'click' && o.op.at.x !== 200) return no('blocked', `at ${o.op.at.x},${o.op.at.y}`);
    if (o.op.text === 'nudge') return tell({ t: 'yield' }), no('user', 'The user moved the mouse.', 2);
    if (o.op.text === 'takeover') return tell({ t: 'takeover' }), no('user', 'The user took over.');
  }
  tell({ t: 'result', id, ok: true, value: t === 'windows' ? [{ id: '7', title: 'Demo', app: 'demo.exe', name: 'Demo', pid: 4, bounds: { x: 0, y: 0, width: 800, height: 600 }, focused: true }] : t === 'cursor' ? { x: 0, y: 0 } : t === 'connect' ? { ok: true } : true });
};
createInterface({ input: process.stdin }).on('line', (line) => {
  const { id, t, ...o } = JSON.parse(line);
  if (what === 'act') return act(id, t, o);
  if (what === 'read') {
    const button = (x) => ({ role: 'button', name: 'Send', bounds: { x, y: 100, width: 60, height: 40 }, enabled: true });
    return tell({ id, value: t === 'read' ? { elements: [button(100), button(9000)], truncated: false } : button(100) });
  }
  if (t === 'cancel') process.exit(3);
  if (t === 'start' && process.env.FAKE_RUST === 'blind') return tell({ id, error: what === 'see' ? 'No picture of the screen.' : 'UnknownError: 0x1' });
  if (t === 'start' && o.deviceId === 'mute') return tell({ id, error: 'NotAllowedError: Permission denied' });
  if (t === 'attend') { tell({ t: 'heard', head: Buffer.from('hey').toString('base64'), all: null }); return tell({ id, value: true }); }
  if (t === 'finish') return tell({ id, value: { wav: Buffer.from('abc').toString('base64'), loud: 0.1, seconds: 2, pause: 1 } });
  if (t === 'grab') return tell({ id, value: { jpeg: Buffer.from('jpeg').toString('base64'), width: o.frame.width, height: o.frame.height, tookMs: 1 } });
  tell({ id, value: t === 'play' ? { ...o } : null });
}).on('close', () => process.exit());
