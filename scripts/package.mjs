/**
 * Makes a standalone app in release/. Run it on the system you are building for:
 * the native bridge (koffi) is installed per platform.
 *
 * macOS signing: set APPLE_IDENTITY to a "Developer ID Application" name. Without
 * it the app is unsigned, and macOS forgets its permissions after every build.
 */
import { packager } from '@electron/packager';
import { flipFuses, FuseV1Options, FuseVersion } from '@electron/fuses';
import { execFileSync } from 'node:child_process';
import { cpSync, existsSync, mkdirSync, readdirSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { dirname, join } from 'node:path';
import { fileURLToPath } from 'node:url';

const root = join(dirname(fileURLToPath(import.meta.url)), '..');
/** --out=<folder> builds somewhere else, for example while the app in release/ is running. */
const target = process.argv.find((a) => a.startsWith('--out='))?.slice(6) ?? join(root, 'release');
const stage = join(target, '.stage');
const manifest = JSON.parse(readFileSync(join(root, 'package.json'), 'utf8'));
const { platform, arch } = process;

// ---- Stage: the bundles plus the one native module ---------------------------------
rmSync(stage, { recursive: true, force: true });
mkdirSync(stage, { recursive: true });
execFileSync(process.execPath, [join(root, 'scripts', 'build.mjs'), `--out=${join(stage, 'dist')}`], { stdio: 'inherit' });
const { name, version, productName, description } = manifest;
writeFileSync(join(stage, 'package.json'), JSON.stringify({ name, version, productName, description, main: 'dist/main.cjs' }));
const native = `@koromix/koffi-${platform}-${arch}`;
if (!existsSync(join(root, 'node_modules', native))) throw new Error(`${native} is not installed. Run npm install on this system first.`);
for (const f of ['package.json', 'index.cjs', 'LICENSE.txt', 'src/koffi/index.cjs', 'src/koffi/src/static.cjs', 'src/koffi/src/trampolines.cjs']) cpSync(join(root, 'node_modules/koffi', f), join(stage, 'node_modules/koffi', f));
cpSync(join(root, 'node_modules', native), join(stage, 'node_modules', native), { recursive: true });

// ---- Licences of everything that ships -----------------------------------------------
const shipped = ['@fontsource-variable/instrument-sans', 'koffi', 'react', 'react-dom', 'scheduler', 'zod'];
writeFileSync(join(stage, 'THIRD-PARTY-LICENSES.txt'), shipped.filter((n) => existsSync(join(root, 'node_modules', n))).map((n) => {
  const dir = join(root, 'node_modules', n);
  const p = JSON.parse(readFileSync(join(dir, 'package.json'), 'utf8'));
  const file = readdirSync(dir).find((f) => /^licen[cs]e/i.test(f));
  return `${n} ${p.version} (${p.license})\n${file ? readFileSync(join(dir, file), 'utf8').trim() : `The package comes without a licence file. Its text is published at ${String(p.repository?.url ?? p.repository ?? p.homepage).replace(/^git\+|\.git$/g, '')}`}\n`;
}).concat(existsSync(join(stage, 'dist', 'helper.exe')) ? readFileSync(join(root, 'native', 'LICENSES.txt'), 'utf8') : []).join(`\n${'-'.repeat(72)}\n\n`));

// ---- Package ------------------------------------------------------------------------------
const identity = process.env.APPLE_IDENTITY;
const [out] = await packager({
  dir: stage, out: target, overwrite: true, platform, arch,
  name: productName, appBundleId: 'app.glyphs.desktop', appVersion: version,
  electronVersion: manifest.devDependencies.electron,
  icon: join(stage, 'dist', 'assets', platform === 'win32' ? 'icon.ico' : 'icon.icns'),
  asar: { unpack: '**/{*.node,helper.exe}' },
  extraResource: [join(stage, 'THIRD-PARTY-LICENSES.txt')],
  prune: false,
  win32metadata: { CompanyName: productName, FileDescription: productName, ProductName: productName, InternalName: productName },
  appCategoryType: 'public.app-category.productivity',
  extendInfo: {
    LSUIElement: true,
    NSMicrophoneUsageDescription: 'To hear you while you hold the key to talk, and “Hey Glyphs” while it waits in the menu bar.',
    NSScreenCaptureUsageDescription: 'To see your screen while a task is running.',
  },
  ...(identity ? {
    osxSign: { identity, optionsForFile: () => ({ hardenedRuntime: true, entitlements: join(root, 'scripts', 'entitlements.plist') }) },
  } : {}),
  afterCopyExtraResources: [async ({ buildPath, platform: p }) => {
    const binary = p === 'win32' ? `${productName}.exe` : p === 'darwin' ? `${productName}.app/Contents/MacOS/${productName}` : productName;
    if (!existsSync(join(buildPath, binary))) return;
    // The installed program should only ever run as this app, not as a general Node runtime.
    await flipFuses(join(buildPath, binary), {
      version: FuseVersion.V1,
      resetAdHocDarwinSignature: p === 'darwin' && !identity,
      [FuseV1Options.RunAsNode]: false,
      [FuseV1Options.EnableNodeOptionsEnvironmentVariable]: false,
      [FuseV1Options.EnableNodeCliInspectArguments]: false,
      [FuseV1Options.OnlyLoadAppFromAsar]: true,
    });
  }],
});
rmSync(stage, { recursive: true, force: true });
console.log(`Packaged: ${out}`);
