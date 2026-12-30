/** Bundles every process into dist/. Usage: node scripts/build.mjs [--e2e] [--dev] [--out=folder] */
import { build } from 'esbuild';
import { copyFile, mkdir, readFile, rm, writeFile } from 'node:fs/promises';
import { dirname, join } from 'node:path';
import { fileURLToPath } from 'node:url';
import { makeIcons } from './icons.mjs';

const root = join(dirname(fileURLToPath(import.meta.url)), '..');
const dist = process.argv.find((a) => a.startsWith('--out='))?.slice(6) ?? join(root, 'dist');
const e2e = process.argv.includes('--e2e');
const dev = process.argv.includes('--dev') || e2e;
const out = (...p) => join(dist, ...p);

await rm(dist, { recursive: true, force: true });
await mkdir(out('renderer'), { recursive: true });

/** Where new versions are published, "owner/repository" on GitHub. */
const { updates = '' } = JSON.parse(await readFile(join(root, 'package.json'), 'utf8'));

const common = { bundle: true, minify: !dev, sourcemap: dev ? 'linked' : false, legalComments: 'none', logLevel: 'warning', absWorkingDir: root };

const node = {
  ...common, platform: 'node', format: 'cjs', target: 'node24', external: ['electron', 'koffi'],
  define: { 'import.meta.url': '__importMetaUrl', __UPDATES__: JSON.stringify(updates) },
  banner: { js: 'const __importMetaUrl = require("node:url").pathToFileURL(__filename).href;' },
};
const web = {
  ...common, platform: 'browser', format: 'esm', target: 'chrome140', jsx: 'automatic',
  loader: { '.woff2': 'file' }, assetNames: 'fonts/[name]',
  define: { 'process.env.NODE_ENV': dev ? '"development"' : '"production"' },
};

const CSP = `default-src 'none'; script-src 'self'; style-src 'self' 'unsafe-inline'; font-src 'self'; img-src 'self' data:; connect-src 'self'; media-src 'self' blob:; worker-src 'self' blob:; base-uri 'none'; form-action 'none'`;
const page = (title, body, script, css) => `<!doctype html>
<html lang="en">
<head>
<meta charset="utf-8">
<meta http-equiv="Content-Security-Policy" content="${CSP}">
<title>${title}</title>
${css ? `<link rel="stylesheet" href="./${css}">` : ''}
</head>
<body>
${body}
<script type="module" src="./${script}"></script>
</body>
</html>
`;

const overlayBody = `<div class="corner"></div><div class="corner"></div><div class="corner"></div><div class="corner"></div>
<canvas id="trail"></canvas>
<svg id="drawings" aria-hidden="true"></svg>
<div id="notes"></div>
<div id="target" hidden></div>
<div id="cursor"><svg viewBox="0 0 28 28"><defs><linearGradient id="shine" x1="0" y1="0" x2="1" y2="1"><stop stop-color="#fff" stop-opacity=".5"/><stop offset=".55" stop-color="#fff" stop-opacity="0"/></linearGradient></defs><path class="body" d="M2 2 25.800 9.750 13.700 13.700 9.750 25.800Z"/><path class="shine" d="M2 2 25.800 9.750 13.700 13.700 9.750 25.800Z"/></svg><div id="label" hidden></div></div>`;

await Promise.all([
  build({ ...node, entryPoints: { main: 'src/main/index.ts', 'input-host': 'src/services/input/host.ts', 'ui-host': 'src/services/ui-tree/host.ts', 'eyes-host': 'src/services/capture/eyes-host.ts' }, outdir: dist, outExtension: { '.js': '.cjs' } }),
  // Sandboxed preloads may only require "electron".
  build({ ...common, platform: 'node', format: 'cjs', target: 'chrome140', external: ['electron'], entryPoints: { 'preload-ui': 'src/preload/ui.ts', 'preload-worker': 'src/preload/worker.ts' }, outdir: dist, outExtension: { '.js': '.cjs' } }),
  build({
    ...web, outdir: out('renderer'),
    entryPoints: {
      panel: 'src/renderer/panel/panel.tsx', 'panel-style': 'src/renderer/panel/panel.css',
      settings: 'src/renderer/settings/settings.tsx', 'settings-style': 'src/renderer/settings/settings.css',
      overlay: 'src/renderer/overlay/overlay.ts', 'overlay-style': 'src/renderer/overlay/overlay.css',
      capture: 'src/renderer/capture/capture.ts', voice: 'src/renderer/voice/voice.ts', tap: 'src/renderer/voice/tap.ts',
      reader: 'src/renderer/reader/reader.ts',
    },
  }),
  writeFile(out('renderer', 'panel.html'), page('Panel', '<div id="root"></div>', 'panel.js', 'panel-style.css')),
  writeFile(out('renderer', 'settings.html'), page('Settings', '<div id="root"></div>', 'settings.js', 'settings-style.css')),
  writeFile(out('renderer', 'overlay.html'), page('Overlay', overlayBody, 'overlay.js', 'overlay-style.css')),
  writeFile(out('renderer', 'capture.html'), page('Capture', '', 'capture.js')),
  writeFile(out('renderer', 'voice.html'), page('Voice', '', 'voice.js')),
  writeFile(out('renderer', 'reader.html'), page('Reader', '', 'reader.js')),
  mkdir(out('assets'), { recursive: true }).then(() => makeIcons(out('assets'))),
  // Built by itself, see native/. Without it the app uses its own processes.
  copyFile(join(root, 'native', 'helper.exe'), out('helper.exe')).catch(() => {}),
  copyFile(join(root, 'rust', 'panel', 'target', 'release', 'glyphs-panel.exe'), out('glyphs-panel.exe')).catch(() => {}),
  e2e && build({ ...node, entryPoints: { e2e: 'test/e2e/main.ts', helpers: 'test/ci/helpers.ts' }, outdir: dist, outExtension: { '.js': '.cjs' } }),
]);
console.log(`Built to ${dist}${dev ? ' (development)' : ''}`);
