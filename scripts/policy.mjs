/**
 * The privacy policy of the app as plain lines, for the installer to show. It is
 * the same text as on the website, so there is only one to keep up to date.
 *
 * "# " begins a heading, "- " a point, anything else is a paragraph.
 */
import { readFileSync } from 'node:fs';
import { join } from 'node:path';

const signs = { '&amp;': '&', '&lt;': '<', '&gt;': '>', '&nbsp;': ' ', '&quot;': '"' };
const plain = (html) => html.replace(/<[^>]+>/g, '').replace(/&\w+;/g, (s) => { if (!signs[s]) throw new Error(`Unknown sign in the privacy policy: ${s}`); return signs[s]; }).replace(/\s+/g, ' ').trim();

export function policy(root) {
  const html = readFileSync(join(root, 'website/src/privacy.html'), 'utf8').replace(/\r/g, '');
  const app = html.match(/<h2>The Glyphs app<\/h2>([\s\S]*?)<h2>/)?.[1];
  const lines = [...(app ?? '').matchAll(/<(h3|p|li)>([\s\S]*?)<\/\1>/g)].map(([, tag, text]) => ({ h3: '# ', p: '', li: '- ' })[tag] + plain(text));
  if (lines.length < 10) throw new Error('The part about the app is missing in website/src/privacy.html.');
  return lines.join('\n');
}
