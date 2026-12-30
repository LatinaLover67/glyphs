// Stands in for the program in Rust in the unit tests.
import { createInterface } from 'node:readline';

const [what] = process.argv.slice(2), tell = (o) => console.log(JSON.stringify(o));
if (process.env.FAKE_RUST === 'dead') process.exit(1);
tell({ t: 'ready' });
createInterface({ input: process.stdin }).on('line', (line) => {
  const { id, t, ...o } = JSON.parse(line);
  if (t === 'cancel') process.exit(3);
  if (t === 'start' && process.env.FAKE_RUST === 'blind') return tell({ id, error: what === 'see' ? 'No picture of the screen.' : 'UnknownError: 0x1' });
  if (t === 'start' && o.deviceId === 'mute') return tell({ id, error: 'NotAllowedError: Permission denied' });
  if (t === 'attend') { tell({ t: 'heard', head: Buffer.from('hey').toString('base64'), all: null }); return tell({ id, value: true }); }
  if (t === 'finish') return tell({ id, value: { wav: Buffer.from('abc').toString('base64'), loud: 0.1, seconds: 2, pause: 1 } });
  if (t === 'grab') return tell({ id, value: { jpeg: Buffer.from('jpeg').toString('base64'), width: o.frame.width, height: o.frame.height, tookMs: 1 } });
  tell({ id, value: t === 'play' ? { ...o } : null });
}).on('close', () => process.exit());
