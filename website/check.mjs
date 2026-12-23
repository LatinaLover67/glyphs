/** Goes through the built pages before they are published. `node build.mjs && node check.mjs` */
import { readFile, readdir, stat } from 'node:fs/promises';
import { dirname, join } from 'node:path';
import { fileURLToPath } from 'node:url';

const here = dirname(fileURLToPath(import.meta.url)), out = join(here, 'public');
const wrong = [];
const want = (ok, text) => { if (!ok) wrong.push(text); };
const files = (await readdir(out, { recursive: true, withFileTypes: true })).filter((f) => f.isFile()).map((f) => join(f.parentPath, f.name));
const pages = {};
for (const f of files.filter((f) => f.endsWith('.html'))) pages[f.slice(out.length + 1)] = await readFile(f, 'utf8');
const exists = (p) => files.includes(join(out, p));

const titles = new Set();
for (const [name, html] of Object.entries(pages)) {
  const get = (re) => html.match(re)?.[1] ?? '';
  const title = get(/<title>(.*?)<\/title>/), text = get(/<meta name="description" content="(.*?)"/);
  want(title && title.length <= 65 && !titles.has(title), `${name}: title missing, too long or used twice`);
  titles.add(title);
  want(name === '404.html' || (text.length >= 70 && text.length <= 170), `${name}: description has ${text.length} characters`);
  want((html.match(/<h1/g) ?? []).length === 1, `${name}: needs exactly one main heading`);
  want(/rel="canonical" href="http/.test(html), `${name}: no canonical address`);
  want(html.includes('og:image'), `${name}: no social picture`);
  want(!/\{\{/.test(html), `${name}: an unfilled placeholder`);
  want(!/\son\w+=|\sstyle=|<style|<script>/.test(html), `${name}: inline code, which the security policy blocks`);
  for (const [tag] of html.matchAll(/<img[^>]*>/g)) want(/\salt="/.test(tag) && /\swidth="/.test(tag), `${name}: picture without alt text or size: ${tag}`);
  for (const [, src] of html.matchAll(/<(?:script|img|link rel="(?:stylesheet|preload|icon|manifest)")[^>]*?(?:src|href)="(.*?)"/g)) want(src.startsWith('/'), `${name}: loads from elsewhere: ${src}`);
  for (const [, to] of html.matchAll(/(?:href|src)="(.*?)"/g)) {
    if (/^http/.test(to)) { want(to.startsWith('https:') || to.startsWith('http://localhost'), `${name}: insecure link ${to}`); continue; }
    if (to.startsWith('/_vercel/')) continue;
    const [path, id] = to.split('#'), file = path.split('?')[0];
    const target = file === '' ? name : file === '/' ? 'index.html' : /\.\w+$/.test(file) ? file.slice(1) : `${file.slice(1)}.html`;
    want(exists(target), `${name}: broken link ${to}`);
    if (id) want(pages[target]?.includes(`id="${id}"`), `${name}: no place called ${to}`);
  }
}
const data = pages['index.html'].match(/ld\+json">([\s\S]*?)<\/script>/)[1];
try { JSON.parse(data); } catch { wrong.push('index.html: the structured data is not valid'); }
for (const f of ['robots.txt', 'sitemap.xml', 'favicon.ico', 'site.webmanifest', '404.html', '.well-known/security.txt']) want(exists(f), `missing ${f}`);

// Letters on the accent colour, for every colour on offer: 4.5 to 1 is the standard for text.
const light = (hex) => [1, 3, 5].map((i) => parseInt(hex.slice(i, i + 2), 16) / 255).map((c) => (c <= 0.04045 ? c / 12.92 : ((c + 0.055) / 1.055) ** 2.4)).reduce((n, c, i) => n + c * [0.2126, 0.7152, 0.0722][i], 0);
const contrast = (a, b) => { const [x, y] = [light(a), light(b)].sort((m, n) => n - m); return (x + 0.05) / (y + 0.05); };
const js = await readFile(join(out, 'assets', 'site.js'), 'utf8');
for (const [, ink] of js.matchAll(/\['(#\w{6})'/g)) want(contrast(ink, light(ink) > 0.179 ? '#0a0912' : '#ffffff') >= 4.5, `${ink}: letters on it are hard to read`);
want(contrast('#bcb9d0', '#0a0912') >= 4.5 && contrast('#bcb9d0', '#211c42') >= 4.5, 'muted text is hard to read');

// What a visitor downloads for the start page.
let weight = 0;
for (const f of ['index.html', ...['style.css', 'site.js', 'scene.svg', 'icon.svg', 'instrument-sans.woff2'].map((a) => join('assets', a))]) weight += (await stat(join(out, f))).size;
want(weight < 150_000, `start page weighs ${weight} bytes`);
for (const f of files) want((await stat(f)).size < 200_000, `${f} is too large`);

// Nothing private may end up in the pages.
for (const f of files.filter((f) => /\.(html|js|css|svg|txt|xml|webmanifest)$/.test(f))) {
  want(!/sk-[\w-]{16,}|gh[pousr]_\w{20,}|AKIA\w{16}|[A-Z]:\\Users\\|-----BEGIN/.test(await readFile(f, 'utf8')), `${f}: looks like it holds a key or a path from someone's computer`);
}

if (wrong.length) { console.error(wrong.join('\n')); process.exit(1); }
console.log(`${Object.keys(pages).length} pages fine. The start page weighs ${Math.round(weight / 1024)} KB before compression.`);
