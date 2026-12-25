import { app, dialog, shell } from 'electron';
import { existsSync, mkdtempSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { dirname, join } from 'node:path';
import { installerRunner } from '../services/update/run.ts';
import { APP_NAME } from '../shared/brand.ts';
import { openRemover } from './remove.ts';
import { registerScheme, startApp, type RunningApp } from './app.ts';
import { selfCheck } from './self-check.ts';
import { installerIn } from './setup.ts';
import { HIDDEN, QUIT, startWithSystem } from './startup.ts';

/** "updates" in package.json, put in by scripts/build.mjs. */
declare const __UPDATES__: string;

app.setName(APP_NAME);
// The check has a profile of its own, so that it never touches the one of a Glyphs that is running.
if (process.argv.includes('--self-check')) app.setPath('userData', mkdtempSync(join(tmpdir(), 'glyphs-check-')));
registerScheme();

if (process.argv.includes('--self-check')) {
  app.whenReady().then(() => selfCheck(__dirname)).then((ok) => app.exit(ok ? 0 : 1), (err: Error) => {
    console.error(err.message);
    app.exit(1);
  });
} else if (!app.requestSingleInstanceLock() || process.argv.includes(QUIT)) app.quit();
else {
  let running: RunningApp | null = null;
  // The system starting it a second time is no reason to come forward.
  app.on('second-instance', (_e, argv) => {
    const installer = installerIn(argv);
    if (argv.includes(QUIT)) app.quit();
    else if (installer) running?.followInstaller(installer);
    else if (!argv.includes(HIDDEN)) running?.panel.show(true);
  });
  app.on('activate', () => running?.panel.show(true));
  app.on('window-all-closed', () => { /* lives in the tray until the user quits */ });
  app.whenReady()
    .then(async () => {
      app.dock?.hide();
      const hidden = process.argv.includes(HIDDEN) || (process.platform === 'darwin' && app.getLoginItemSettings().wasOpenedAtLogin);
      // A copy that is being developed or tested, with a profile of its own, does not belong there.
      const real = app.isPackaged && !app.commandLine.hasSwitch('user-data-dir');
      const installed = real && process.platform === 'win32' && existsSync(join(dirname(process.execPath), 'installed.txt'));
      running = await startApp({ dist: __dirname, hidden, installer: installerIn(process.argv), ...(installed && { update: { repo: __UPDATES__, run: installerRunner() }, uninstall: openRemover(join(dirname(process.execPath), `Uninstall ${APP_NAME}.exe`), () => void shell.openExternal('ms-settings:appsfeatures')) }), ...(real && { onStartup: (on, asked) => startWithSystem(app, process.execPath, on, asked) }) });
    })
    .catch((err: Error) => {
      dialog.showErrorBox(`${APP_NAME} could not start`, err.message);
      app.quit();
    });
}
