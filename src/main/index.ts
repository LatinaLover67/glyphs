import { app, dialog, shell } from 'electron';
import { existsSync, mkdtempSync, readFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { dirname, join } from 'node:path';
import { installerRunner } from '../services/update/run.ts';
import { APP_NAME } from '../shared/brand.ts';
import { openRemover } from './remove.ts';
import { registerScheme, startApp, type RunningApp } from './app.ts';
import { selfCheck } from './self-check.ts';
import { installerIn } from './setup.ts';
import { HIDDEN, QUIT, startWithSystem } from './startup.ts';
import { addToMenu, linuxLogin, ownProgram, removeFromMenu } from './linux.ts';
import { byItself, fileKey, homeOf, remove, replacer } from '../services/update/unix.ts';

/** "updates" in package.json, put in by scripts/build.mjs. */
declare const __UPDATES__: string;

/** For desktops that only take keys from their own settings: once to begin to talk, once more to end it. */
const TALK = '--talk';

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
    else if (argv.includes(TALK)) running?.talkOnce();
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
      const home = real ? homeOf(process.platform, process.execPath, process.env) : null;
      const login = process.platform === 'linux' ? linuxLogin() : app, program = home && home.kind !== 'mac' ? home.path : ownProgram();
      if (home && process.platform === 'linux' && byItself(home)) try { addToMenu(home.path, readFileSync(join(__dirname, 'assets', 'icon.png'))); } catch { /* it can still be opened from its folder */ }
      running = await startApp({ dist: __dirname, hidden, installer: installerIn(process.argv), welcome: real && process.platform !== 'win32', ...(installed && { update: { repo: __UPDATES__, run: installerRunner() }, uninstall: openRemover(join(dirname(process.execPath), `Uninstall ${APP_NAME}.exe`), () => void shell.openExternal('ms-settings:appsfeatures')) }), ...(home && {
        update: { repo: __UPDATES__, file: fileKey(home, process.arch), byHand: !byItself(home), run: replacer(home, app, HIDDEN) },
        uninstall: async (all, { settings, downloads }) => {
          const trash = (path: string): Promise<void> => shell.trashItem(path);
          startWithSystem(login, program, false, true);
          if (byItself(home)) removeFromMenu();
          // Settings and downloads share a folder there. Without the first, only what can be fetched again goes.
          await remove(home, { quit: () => app.quit(), trash }, all ? [settings] : ['models', 'claude', 'updates'].map((d) => join(downloads, d)));
        },
      }), ...(real && { onStartup: (on, asked) => startWithSystem(login, program, on, asked) }) });
    })
    .catch((err: Error) => {
      dialog.showErrorBox(`${APP_NAME} could not start`, err.message);
      app.quit();
    });
}
