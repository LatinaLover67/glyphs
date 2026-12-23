/**
 * Makes "Glyphs.exe", the one file that other people download and run, out of the
 * packaged app. Everything it takes comes with Windows: the C# compiler of the
 * .NET Framework, which is also what the installer runs on, and the packing.
 *
 *   node scripts/installer.mjs [--app=folder] [--out=folder] [--remover=file]
 *
 * --without-app leaves the app out, to look at the window quickly.
 * --only-remover makes nothing but "Uninstall Glyphs.exe", which lies beside the
 * app. It has to be signed before it is packed; --remover then takes the signed one.
 */
import { execFileSync } from 'node:child_process';
import { cpSync, existsSync, mkdirSync, mkdtempSync, readFileSync, rmSync, statSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { dirname, join } from 'node:path';
import { fileURLToPath } from 'node:url';
import { makeIcons } from './icons.mjs';
import { oneWeight } from './setup/font.mjs';
import { policy } from './setup/policy.mjs';

if (process.platform !== 'win32') throw new Error('The installer is made on Windows.');
const root = join(dirname(fileURLToPath(import.meta.url)), '..'), from = join(root, 'scripts', 'setup');
const option = (name, usual) => process.argv.find((a) => a.startsWith(`--${name}=`))?.slice(name.length + 3) ?? usual;
const app = option('app', join(root, 'release', 'Glyphs-win32-x64')), out = option('out', join(root, 'release'));
const { version } = JSON.parse(readFileSync(join(root, 'package.json'), 'utf8'));
const net = join(process.env.SystemRoot, 'Microsoft.NET', 'Framework64', 'v4.0.30319');
const work = mkdtempSync(join(tmpdir(), 'glyphs-setup-'));

try {
  await makeIcons(work);
  const woff2 = readFileSync(join(root, 'node_modules/@fontsource-variable/instrument-sans/files/instrument-sans-latin-wght-normal.woff2'));
  for (const [name, weight] of [['Text', 400], ['Strong', 600]]) writeFileSync(join(work, `${name}.ttf`), oneWeight(woff2, weight, `Glyphs ${name}`));

  const powershell = (script) => execFileSync('powershell.exe', ['-NoProfile', '-NonInteractive', '-ExecutionPolicy', 'Bypass', '-Command', script], { stdio: ['ignore', 'inherit', 'inherit'] });
  // Fonts are only found in this kind of list.
  powershell(`$w = New-Object System.Resources.ResourceWriter '${join(work, 'fonts.resources')}'; foreach ($n in 'Text','Strong') { $w.AddResource("fonts/$($n.ToLower()).ttf", (New-Object IO.MemoryStream (,[IO.File]::ReadAllBytes("${work}\\$n.ttf")))) }; $w.Close()`);

  writeFileSync(join(work, 'app.manifest'), `<?xml version="1.0" encoding="utf-8"?>
<assembly manifestVersion="1.0" xmlns="urn:schemas-microsoft-com:asm.v1">
  <assemblyIdentity name="Glyphs.Setup" version="${version}.0"/>
  <trustInfo xmlns="urn:schemas-microsoft-com:asm.v3"><security><requestedPrivileges><requestedExecutionLevel level="asInvoker" uiAccess="false"/></requestedPrivileges></security></trustInfo>
  <compatibility xmlns="urn:schemas-microsoft-com:compatibility.v1"><application><supportedOS Id="{8e0f7a12-bfb3-4fe8-b9a5-48fd50a15a9a}"/></application></compatibility>
  <application xmlns="urn:schemas-microsoft-com:asm.v3"><windowsSettings><dpiAware xmlns="http://schemas.microsoft.com/SMI/2005/WindowsSettings">true</dpiAware></windowsSettings></application>
  <dependency><dependentAssembly><assemblyIdentity type="win32" name="Microsoft.Windows.Common-Controls" version="6.0.0.0" processorArchitecture="*" publicKeyToken="6595b64144ccf1df" language="*"/></dependentAssembly></dependency>
</assembly>`);

  writeFileSync(join(work, 'privacy.txt'), policy(root));

  const compile = (name, title, parcel) => {
    const info = join(work, 'Info.cs'), to = join(work, name);
    writeFileSync(info, `[assembly: System.Reflection.AssemblyTitle("${title}")] [assembly: System.Reflection.AssemblyVersion("${version}.0")] [assembly: System.Reflection.AssemblyFileVersion("${version}")]`);
    execFileSync(join(net, 'csc.exe'), ['/nologo', '/target:winexe', '/platform:x64', '/optimize+', '/codepage:65001', `/out:${to}`, `/win32icon:${join(work, 'icon.ico')}`, `/win32manifest:${join(work, 'app.manifest')}`,
      ...['System.Xaml.dll', 'WPF/PresentationCore.dll', 'WPF/PresentationFramework.dll', 'WPF/WindowsBase.dll', 'System.Core.dll', 'System.Drawing.dll', 'System.Windows.Forms.dll'].map((d) => `/reference:${join(net, d)}`),
      `/resource:${join(work, 'fonts.resources')},${name.replace(/\.exe$/, '')}.g.resources`, `/resource:${join(from, 'window.xaml')},window.xaml`, `/resource:${join(work, 'icon.png')},icon.png`, `/resource:${join(work, 'icon.ico')},icon.ico`, `/resource:${join(work, 'privacy.txt')},privacy.txt`,
      ...(parcel ? [`/resource:${parcel},parcel`] : []), ...['Setup.cs', 'Motion.cs', 'Line.cs', 'Job.cs', 'Glass.cs', 'Parcel.cs'].map((f) => join(from, f)), info], { stdio: ['ignore', 'inherit', 'inherit'] });
    return to;
  };

  mkdirSync(out, { recursive: true });
  const ready = option('remover'), remover = ready ?? compile('Uninstall Glyphs.exe', 'Uninstall Glyphs');
  if (process.argv.includes('--only-remover')) cpSync(remover, join(out, 'Uninstall Glyphs.exe'));
  else {
    const stage = join(work, 'app');
    if (process.argv.includes('--without-app')) mkdirSync(stage);
    else {
      if (!existsSync(join(app, 'Glyphs.exe'))) throw new Error(`There is no packaged app in ${app}. Run "npm run package" first.`);
      cpSync(app, stage, { recursive: true });
    }
    cpSync(remover, join(stage, 'Uninstall Glyphs.exe'));

    // The packing is part of the installer's own code, so its compiler can run it, too.
    writeFileSync(join(work, 'Pack.cs'), 'static class Pack { static void Main(string[] a) { Parcel.Pack(a[0], a[1], a[2]); } }');
    execFileSync(join(net, 'csc.exe'), ['/nologo', '/platform:x64', '/optimize+', `/out:${join(work, 'pack.exe')}`, `/reference:${join(net, 'System.Core.dll')}`, join(work, 'Pack.cs'), join(from, 'Parcel.cs')], { stdio: ['ignore', 'inherit', 'inherit'] });
    const parcel = join(work, 'parcel.bin');
    execFileSync(join(work, 'pack.exe'), [stage, version, parcel], { stdio: ['ignore', 'inherit', 'inherit'] });

    const made = compile('Glyphs.exe', 'Glyphs', parcel), to = join(out, 'Glyphs.exe');
    cpSync(made, to);
    console.log(`Installer: ${to} (${(statSync(to).size / 2 ** 20).toFixed(0)} MB)`);
  }
} finally {
  rmSync(work, { recursive: true, force: true });
}
