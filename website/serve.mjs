/** Shows public/ on this computer the way Vercel would, with the same headers. `node serve.mjs` */
import { createServer } from 'node:http';
import { readFile } from 'node:fs/promises';
import { dirname, extname, join, normalize } from 'node:path';
import { fileURLToPath } from 'node:url';

const here = dirname(fileURLToPath(import.meta.url));
const { headers } = JSON.parse(await readFile(join(here, 'vercel.json'), 'utf8'));
const TYPES = { '.html': 'text/html; charset=utf-8', '.css': 'text/css', '.js': 'text/javascript', '.svg': 'image/svg+xml', '.png': 'image/png', '.jpg': 'image/jpeg', '.ico': 'image/x-icon', '.woff2': 'font/woff2', '.xml': 'application/xml', '.txt': 'text/plain; charset=utf-8', '.webmanifest': 'application/manifest+json' };

createServer(async (req, res) => {
  const path = decodeURIComponent(new URL(req.url, 'http://x').pathname);
  for (const rule of headers) {
    // The local copy has no HTTPS, so it must not ask for it.
    if (new RegExp(`^${rule.source}$`).test(path)) for (const { key, value } of rule.headers) if (key !== 'Strict-Transport-Security') res.setHeader(key, value.replace('; upgrade-insecure-requests', ''));
  }
  const file = join(here, 'public', normalize(path === '/' ? '/index.html' : extname(path) ? path : `${path}.html`));
  try {
    if (!file.startsWith(join(here, 'public'))) throw new Error('outside');
    const data = await readFile(file);
    res.writeHead(200, { 'Content-Type': TYPES[extname(file)] ?? 'application/octet-stream' }).end(data);
  } catch {
    res.writeHead(404, { 'Content-Type': TYPES['.html'] }).end(await readFile(join(here, 'public', '404.html')));
  }
}).listen(4173, '127.0.0.1', () => console.log('http://localhost:4173'));
