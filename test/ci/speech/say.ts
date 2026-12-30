/** Lets the natural voice say what people ask Glyphs for: say.ts <folder for the recordings> <folder for the models> */
import { mkdirSync, writeFileSync } from 'node:fs';
import { join, resolve } from 'node:path';
import { LocalModel } from '../../../src/services/local/model.ts';
import { silence } from '../../../src/services/local/sound.ts';
import { Speaker } from '../../../src/services/local/speaker.ts';

const [out, dir] = process.argv.slice(2).map((p) => resolve(p)) as [string, string];
const VOICES = ['af_heart', 'am_michael', 'bf_emma', 'bm_george', 'af_bella'];
const SAID = [
  'Hey Glyphs, wake up.', 'Hey Glyphs.', 'Hey Glyphs, wake up and open YouTube.', 'Hey Glyphs, what is on my screen?', 'Stop.', 'Undo that.', 'Open YouTube.',
  'Open Google Docs in my browser.', 'Search for lofi hip hop on YouTube and play the first video.', 'Turn the volume down to thirty.', 'Switch to dark mode.',
  'Make a new folder on the desktop called holiday pictures.', 'Rename report to summary.', 'Close this window.', 'Scroll down a bit.', 'Click the blue button.',
  'Write an email to Dana and say that I will be ten minutes late.', 'Remind me in twenty minutes to take the pizza out of the oven.', 'What does this error mean?',
  'Play GeoGuessr for me.', 'Take a screenshot and put it into the document.', 'Find the cheapest flight to Lisbon in March.', 'Open the settings and turn off notifications.',
  'Copy the second paragraph and paste it at the end.', 'Turn the sound off.', 'Reply with sounds good, see you tomorrow.', 'Open Discord and mute the general channel.',
  'Which of these laptops has the most memory?', 'Add milk and eggs to my shopping list.', 'Go back to the last page.', 'Yes, send it.', 'No, cancel that.',
];
mkdirSync(out, { recursive: true });
const model = new LocalModel({ dir, fetch, onState: () => {} });
const speaker = new Speaker({ dir, fetch, program: () => model.program(), onState: () => {} });
await Promise.all([model.install(), speaker.install()]);
const list: { file: string; text: string }[] = [];
for (const [i, text] of SAID.entries()) {
  const parts: number[] = Array(4800).fill(0);
  for await (const p of speaker.say(text, VOICES[i % VOICES.length]!, 1, new AbortController().signal)) {
    const from = new Int16Array(p.slice().buffer, 0, p.length >> 1);
    for (let k = 0; k * 1.5 < from.length - 1; k++) { const at = k * 1.5, low = Math.floor(at); parts.push(Math.round(from[low]! + (from[low + 1]! - from[low]!) * (at - low))); }
  }
  parts.push(...Array(6400).fill(0));
  const wav = Buffer.from(silence(parts.length / 16_000));
  parts.forEach((v, k) => wav.writeInt16LE(v, 44 + k * 2));
  writeFileSync(join(out, `ask-${i}.wav`), wav);
  list.push({ file: `ask-${i}.wav`, text });
}
writeFileSync(join(out, 'ask.json'), JSON.stringify(list));
speaker.stop();
model.stop();
