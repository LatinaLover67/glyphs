/**
 * Builds the website into public/. No packages needed: `node build.mjs`.
 * On Vercel the address and the repository come from the project itself.
 */
import { createHash } from 'node:crypto';
import { cp, mkdir, readFile, readdir, rm, writeFile } from 'node:fs/promises';
import { dirname, join } from 'node:path';
import { fileURLToPath } from 'node:url';

const here = dirname(fileURLToPath(import.meta.url));
const src = join(here, 'src'), out = join(here, 'public');
const site = JSON.parse(await readFile(join(here, 'site.json'), 'utf8'));
const env = process.env;

const repo = site.repo || (env.VERCEL_GIT_REPO_OWNER ? `${env.VERCEL_GIT_REPO_OWNER}/${env.VERCEL_GIT_REPO_SLUG}` : '');
const url = (site.url || (env.VERCEL_PROJECT_PRODUCTION_URL ? `https://${env.VERCEL_PROJECT_PRODUCTION_URL}` : '')).replace(/\/$/, '');
if (env.VERCEL && (!repo || !url)) throw new Error('Set "repo" and "url" in site.json.');
if (!repo || !url) console.warn('No repository or address yet: links lead to placeholders.');

const github = `https://github.com/${repo || 'owner/glyphs'}`;
const origin = url || 'http://localhost:4173';

await rm(out, { recursive: true, force: true });
await mkdir(out, { recursive: true });
await cp(src, out, { recursive: true, filter: (f) => !f.endsWith('.html') });

// A changed file gets a new address, so browsers may keep the old one forever.
const stamp = {};
for (const f of await readdir(join(out, 'assets'))) {
  stamp[f] = createHash('sha256').update(await readFile(join(out, 'assets', f))).digest('hex').slice(0, 10);
}
const stamped = (text) => text.replace(/\/assets\/([\w.-]+)/g, (whole, f) => {
  if (!stamp[f]) throw new Error(`Missing file: ${whole}`);
  return `${whole}?v=${stamp[f]}`;
});
const css = join(out, 'assets', 'style.css');
const styles = stamped((await readFile(css, 'utf8')).replace(/\/\*[\s\S]*?\*\//g, '').replace(/\n\s*/g, '\n').replace(/\n+/g, '\n').trim());
await writeFile(css, styles);
stamp['style.css'] = createHash('sha256').update(styles).digest('hex').slice(0, 10);

// Every file of the newest release, by what it is for.
const file = (name, text, mark = '') => `<a href="${github}/releases/latest/download/Glyphs${name}"${mark && ` data-for="${mark}"`}>${text}</a>`;
const downloads = `<dl class="gets">
        <div data-system="win"><dt>Windows 11</dt><dd>${file('.exe', 'Glyphs.exe', 'win')}</dd></div>
        <div data-system="mac"><dt>Mac</dt><dd>${file('-mac-arm64.dmg', 'Apple chip', 'mac')}${file('-mac-x64.dmg', 'Intel, without voice', 'mac-intel')}</dd></div>
        <div data-system="linux" id="linux"><dt>Linux</dt><dd>${file('-linux-x64.deb', 'Ubuntu, Debian, Mint')}${file('-linux-x64.rpm', 'Fedora, openSUSE')}${file('-linux-x64.pkg.tar.zst', 'Arch, Manjaro')}${file('-linux-x64.AppImage', 'Any other: AppImage')}${file('-linux-x64.tar.gz', 'or a folder')}</dd></div>
        <div data-system="linux"><dt>Linux with an ARM chip</dt><dd>${file('-linux-arm64.deb', 'Ubuntu, Debian')}${file('-linux-arm64.rpm', 'Fedora, openSUSE')}${file('-linux-arm64.AppImage', 'AppImage')}${file('-linux-arm64.tar.gz', 'Folder')}</dd></div>
      </dl>`;

const words = {
  origin, github,
  // "others" in site.json: does the newest release have files for macOS and Linux?
  ...(site.others ? {
    systems: 'Windows, Mac and Linux', computer: 'computer', needs: 'Needs Windows 11, macOS 13 or a Linux desktop, and your own Claude plan.', os: 'Windows 11, macOS 13, Linux',
    onmac: 'Yes, with macOS 13 or newer. It is new there and has only been tried on test machines so far, so tell us what goes wrong. It has no Apple certificate, so macOS stops it at first: allow it under System Settings, Privacy &amp; Security. After each update macOS asks for its permissions again. On a Mac with an Intel chip there is no voice.',
    onlinux: 'Yes, on Wayland and on X11, with packages for Ubuntu, Debian, Mint, Fedora, openSUSE and Arch, and an AppImage for the others. GNOME and KDE ask you once whether Glyphs may see and control the screen. It is new there and has only been tried on test machines so far. It needs a desktop with glibc, so Alpine Linux is not among them.',
    steps: 'The installer does the rest, without administrator rights. On a Mac or Linux, Glyphs asks when you first open it.',
    removing: 'In Settings, App, at the bottom. On Windows you can also open the installer again and choose Uninstall, or use the list of installed apps. Repair is in the installer, too.',
  } : {
    systems: 'Windows 11', computer: 'Windows PC', needs: 'Needs Windows 11 and your own Claude plan.', os: 'Windows 11',
    onmac: `Not yet. Help is welcome on <a href="${github}">GitHub</a>.`,
    onlinux: 'Not yet.',
    steps: 'The installer does the rest, without administrator rights.',
    removing: 'In Settings, App, at the bottom. Or open the installer again and choose Uninstall, or use the list of installed apps in Windows. Repair is in the installer, too.',
  }),
  // "installer" in site.json: is there a GitHub release with Glyphs.exe to download?
  ...(site.installer ? {
    download: `${github}/releases/latest/download/Glyphs.exe`,
    get: 'Download for Windows', getshort: 'Download',
    // site.js offers the one for the visitor's own computer.
    also: site.others ? downloads : '',
    getnote: `About 114 MB. ${site.signed ? 'Signed by SignPath Foundation' : `Not code-signed yet, so Windows${site.others ? ' and macOS' : ''} may show a warning. Signing through SignPath Foundation is planned`}: see the <a href="/code-signing">code signing policy</a>. The <a href="${github}">source code</a> is public.`,
  } : {
    download: `${github}#start`,
    get: 'Get it on GitHub', getshort: 'Get Glyphs',
    also: '',
    getnote: 'There is no ready-made download yet. The code is public, and three commands make the installer on your own computer. <a href="/code-signing">Code signing policy</a>',
  }),
  // "signed" in site.json: is the newest release signed by SignPath Foundation? (docs/SIGNING.md)
  ...(site.signed ? {
    signstate: 'Glyphs is signed, so Windows can tell that a file is ours and that nobody changed it. This page says who does that, and how.',
    signpublisher: 'That is why Windows names SignPath Foundation as the publisher.',
    signcheck: 'You can also right-click the file and look under Properties, Digital Signatures: the signer is SignPath Foundation.',
  } : {
    signstate: '<strong>Glyphs is not signed yet.</strong> It is being prepared for the SignPath Foundation, which signs open source projects for free. This is the policy that applies as soon as they have accepted it. Until then Windows may show a warning, and the fingerprint below is the way to check your download.',
    signpublisher: 'Windows will then name SignPath Foundation as the publisher.',
    signcheck: '',
  }),
  ownername: (repo || 'owner/glyphs').split('/')[0],
  owner: `https://github.com/${(repo || 'owner/glyphs').split('/')[0]}`,
  year: site.updated.slice(0, 4),
  updated: new Date(`${site.updated}T12:00:00Z`).toLocaleDateString('en-GB', { day: 'numeric', month: 'long', year: 'numeric', timeZone: 'UTC' }),
  verification: site.googleVerification ? `<meta name="google-site-verification" content="${site.googleVerification}">` : '',
};
const parts = {};
for (const f of await readdir(join(src, 'parts'))) parts[f.replace('.html', '')] = await readFile(join(src, 'parts', f), 'utf8');
await rm(join(out, 'parts'), { recursive: true, force: true });

const pages = (await readdir(src)).filter((f) => f.endsWith('.html'));
for (const f of pages) {
  const raw = await readFile(join(src, f), 'utf8');
  const [, head, body] = raw.match(/^<!--\s*([\s\S]*?)-->\s*([\s\S]*)$/);
  const page = Object.fromEntries(head.trim().split('\n').map((l) => { const i = l.indexOf(':'); return [l.slice(0, i).trim(), l.slice(i + 1).trim()]; }));
  const path = f === 'index.html' ? '/' : `/${f.replace('.html', '')}`;
  const all = { ...words, ...page, canonical: `${origin}${path}`, robots: page.robots ?? 'index, follow', body, page: f.replace('.html', '') };
  let html = parts.layout;
  // Twice, because parts hold words of their own.
  for (let n = 0; n < 3; n++) html = html.replace(/\{\{(\w+)\}\}/g, (whole, k) => all[k] ?? parts[k] ?? (() => { throw new Error(`${f}: ${whole}`); })());
  await writeFile(join(out, f), stamped(html));
}

const listed = pages.filter((f) => f !== '404.html').map((f) => (f === 'index.html' ? '/' : `/${f.replace('.html', '')}`)).sort();
await writeFile(join(out, 'sitemap.xml'), `<?xml version="1.0" encoding="UTF-8"?>\n<urlset xmlns="http://www.sitemaps.org/schemas/sitemap/0.9">\n${listed.map((p) => `  <url><loc>${origin}${p}</loc><lastmod>${site.updated}</lastmod></url>`).join('\n')}\n</urlset>\n`);
await writeFile(join(out, 'robots.txt'), `User-agent: *\nAllow: /\n\nSitemap: ${origin}/sitemap.xml\n`);
await mkdir(join(out, '.well-known'), { recursive: true });
const expires = new Date(Date.parse(site.updated) + 364 * 864e5).toISOString();
await writeFile(join(out, '.well-known', 'security.txt'), `Contact: ${github}/security/advisories/new\nExpires: ${expires}\nPreferred-Languages: en\n`);
await writeFile(join(out, 'site.webmanifest'), JSON.stringify({
  name: site.name, short_name: site.name, start_url: '/', display: 'browser', background_color: '#0a0912', theme_color: '#8b3dff',
  icons: [192, 512].map((n) => ({ src: `/assets/icon-${n}.png`, sizes: `${n}x${n}`, type: 'image/png' })),
}));
console.log(`Built ${pages.length} pages for ${origin}`);
