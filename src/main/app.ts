import { app, globalShortcut, ipcMain, Menu, nativeImage, nativeTheme, net, powerMonitor, protocol, session, shell, Tray, webContents, type BrowserWindow } from 'electron';
import { existsSync, mkdirSync } from 'node:fs';
import { totalmem } from 'node:os';
import { join, normalize, sep } from 'node:path';
import { pathToFileURL } from 'node:url';
import type { Api, PermissionInfo, Pushes } from '../shared/ipc.ts';
import { canThink, type ChatMessage } from '../shared/state.ts';
import { talkKey } from '../shared/talk.ts';
import { APP_ID, APP_NAME } from '../shared/brand.ts';
import { AgentEngine } from '../services/agent/engine.ts';
import { learn } from '../services/agent/lessons.ts';
import { openRoutines, sayRoutines } from './routines.ts';
import { windowsSystem } from './system.ts';
import { unixSystem } from './unix-system.ts';
import { Intake } from './intake.ts';
import { Panel } from './panel.ts';
import { ownCommand, xid } from './linux.ts';
import { LinuxCapture } from '../services/capture/linux.ts';
import { TimerDesk } from './timers.ts';
import { AppLauncher, type LauncherDeps } from '../services/apps/launcher.ts';
import { PerceptionService } from '../services/capture/perception.ts';
import type { CaptureCalls } from '../services/capture/protocol.ts';
import { RustOverlays } from './rust-over.ts';
import { RustSettings } from './rust-settings.ts';
import { RustEyes } from '../services/capture/rust-eyes.ts';
import { RustVoice } from '../services/voice/rust-voice.ts';
import { Claude, type ClaudeOptions } from '../services/claude/claude.ts';
import { InputController } from '../services/input/controller.ts';
import type { Rect } from '../services/input/protocol.ts';
import { isWayland } from '../services/native/x11.ts';
import { createPaste } from './wayland/paste.ts';
import { createReveal } from './wayland/reveal.ts';
import { WaylandAccess } from './wayland/access.ts';
import { LocalModel, type LocalModelOptions } from '../services/local/model.ts';
import { Speaker } from '../services/local/speaker.ts';
import { isEnglish } from '../services/voice/aloud.ts';
import { Journal } from '../services/security/journal.ts';
import { listPermissions, missingForControl, requestPermission } from '../services/security/permissions.ts';
import { UiTreeService } from '../services/ui-tree/service.ts';
import { Updater, type UpdaterOptions } from '../services/update/updater.ts';
import { VoiceService, type VoiceCalls, type VoiceEvent } from '../services/voice/service.ts';
import type { ReaderCalls } from '../renderer/reader/reader.ts';
import { Attachments } from './attachments.ts';
import { Desktop } from './desktop.ts';
import { createRpc } from './rpc.ts';
import { Setup } from './setup.ts';
import { SettingsStore } from './settings-store.ts';
import { Store } from './store.ts';
import { keyNumber, systemKeys, TalkKey } from './talk-key.ts';
import { createSettingsWindow, createWorkerWindow, ORIGIN, Overlays, PanelWindow, Roles, titleBar, type Role, type WorkerRole } from './windows.ts';

export interface AppOptions {
  /** Folder that holds the built files. */
  dist: string;
  dataDir?: string;
  /** Stay in the tray until the user calls. */
  hidden?: boolean;
  /** Where the installer listens, when it is still setting things up. */
  installer?: string | null;
  /** Whether to start with the computer. `asked` when the user has just used the switch. */
  onStartup?: (on: boolean, asked: boolean) => void;
  /** Only the installed app can update itself. */
  update?: Pick<UpdaterOptions, 'repo' | 'run'> & Partial<UpdaterOptions>;
  /** Opens the uninstaller, or takes Glyphs off this computer, with the settings when `all`. Only there when Glyphs was installed. */
  uninstall?: (all: boolean, folders: { settings: string; downloads: string }) => void | Promise<void>;
  /** There is no installer that asks for the first settings, so Glyphs does it itself. */
  welcome?: boolean;
  /** Only tests pass these. */
  registerShortcut?: boolean;
  /** A sound file that stands in for the microphone. */
  sound?: string;
  local?: Partial<LocalModelOptions>;
  claude?: Partial<ClaudeOptions>;
  launch?: Partial<LauncherDeps>;
}

/** Which window may call what. Anything not listed is refused. */
const ALLOWED: Record<Role, RegExp> = {
  panel: /^(app:state|agent:|voice:|panel:|files:|settings:(open|get|set)$|claude:(connect|cancel|quicker)$|update:install$)/,
  settings: /^(app:(state|quit|uninstall|welcomed)$|settings:(get|set)$|local:|voice:(sample|inputs)$|claude:|update:|permissions:|displays:|history:|memory:|timers:)/,
  overlay: /^settings:get$/,
  capture: /^$/,
  voice: /^$/,
  reader: /^$/,
};

export function registerScheme(): void {
  protocol.registerSchemesAsPrivileged([{ scheme: 'app', privileges: { standard: true, secure: true, supportFetchAPI: true, codeCache: true } }]);
}

export type RunningApp = Awaited<ReturnType<typeof startApp>>;

/** Wires the services together. Call after app.whenReady(). */
export async function startApp(options: AppOptions) {
  // Chromium sets it for itself. Every app that Glyphs opens would inherit it, and then keep the names of its controls to itself.
  if (process.platform === 'linux') delete process.env.NO_AT_BRIDGE;
  const { dist } = options;
  const dataDir = options.dataDir ?? app.getPath('userData');
  mkdirSync(dataDir, { recursive: true });
  app.setAppUserModelId(APP_ID);

  // ---- Serving our own pages, and nothing else ---------------------------------
  const root = join(dist, 'renderer');
  protocol.handle('app', (req) => {
    const path = normalize(join(root, decodeURIComponent(new URL(req.url).pathname)));
    if (!path.startsWith(root + sep)) return new Response(null, { status: 403 });
    return net.fetch(pathToFileURL(path).toString());
  });
  const roles = new Roles();
  const trusted = (contents: Electron.WebContents | null, ...allowed: Role[]): boolean => {
    const role = contents && roles.of(contents.id);
    return Boolean(role && allowed.includes(role) && contents.getURL().startsWith(`${ORIGIN}/`));
  };
  // The screen goes to the capture window only, the microphone to the voice window (and its name to Settings).
  const mayUse = (contents: Electron.WebContents | null, permission: string): boolean =>
    (permission === 'display-capture' && trusted(contents, 'capture')) || (permission === 'media' && trusted(contents, 'voice', 'settings'));
  session.defaultSession.setPermissionRequestHandler((contents, permission, done) => done(mayUse(contents, permission)));
  session.defaultSession.setPermissionCheckHandler((contents, permission) => mayUse(contents, permission));
  app.on('web-contents-created', (_e, contents) => {
    contents.setWindowOpenHandler(() => ({ action: 'deny' }));
    contents.on('will-navigate', (e) => e.preventDefault());
    contents.on('will-attach-webview', (e) => e.preventDefault());
  });

  // ---- Services --------------------------------------------------------------------
  const settings = new SettingsStore(dataDir);
  const journal = new Journal(dataDir, settings.get);
  journal.prune();
  const routines = openRoutines(dataDir);
  const desktop = new Desktop();
  const paths = { uiPreload: join(dist, 'preload-ui.cjs'), workerPreload: join(dist, 'preload-worker.cjs') };

  // Electron's fetch follows the system proxy settings.
  const systemFetch = ((input: string, init: RequestInit) => net.fetch(input, init)) as typeof fetch;
  // Gigabytes do not belong in the part of the profile that Windows copies between computers.
  const heavy = options.dataDir || process.platform !== 'win32' || !process.env.LOCALAPPDATA ? dataDir : join(process.env.LOCALAPPDATA, APP_NAME);
  /** There is room to keep everything ready all the time, so that nothing has to start when the user wants something. */
  const roomy = totalmem() > 7.5e9;
  const local = new LocalModel({
    dir: join(heavy, 'models'),
    fetch: systemFetch,
    onState: (s) => {
      const { hears } = store.get().local;
      store.update({ local: s });
      if (s.hears !== hears) voice.refresh();
      if (s.hears && !hears) getSpeaker();
    },
    ...options.local,
  });
  const speaker = new Speaker({
    dir: options.local?.dir ?? join(heavy, 'models'), fetch: systemFetch, program: () => local.program(),
    onState: (s) => store.update({ speaker: s }),
  });
  /** Whether answers are read by the natural voice, once it is here. */
  const natural = (): boolean => {
    const { speak, who, language } = settings.get().voice;
    return speak !== 'off' && who !== 'system' && (!language || language === 'en') && store.get().local.hears;
  };
  /** It comes by itself for whoever has set up voice. Checks with a profile of their own fetch nothing. */
  const getSpeaker = (): void => { if (!options.dataDir && natural()) void speaker.install(); };
  const claude = new Claude({
    dir: join(heavy, 'claude'),
    stay: () => roomy,
    fetch: systemFetch,
    onState: (s) => {
      const { status } = store.get().claude;
      store.update({ claude: s });
      // The user was in the browser until now.
      if (status === 'signing-in' && s.status === 'ready' && !setup) panel.show(false);
    },
    choice: () => settings.get().claude,
    online: () => net.isOnline(),
    ...options.claude,
  });
  /** Gets Claude ready while the user is still typing or speaking. */
  const wake = (): void => {
    // Right after the start it is not known yet whether it is there.
    void known.then(() => { if (canThink(store.get())) claude.wake(); });
    input.prepare();
    perception.prepare();
  };

  const known = Promise.resolve().then(() => claude.refresh());
  setTimeout(() => {
    perception.findScreens();
    if (!roomy) return;
    void known.then(() => claude.wake());
    if (!eyes && !sight) void worker('capture').catch(() => {});
  }, 3000).unref();

  /** While the installer's window is open. Until it closes, no key and no word brings Glyphs up. */
  let setup: Setup | null = null;

  let settingsWindow: BrowserWindow | null = null;
  /** On Windows they are a program in Rust, and the page is there for when that does not work. */
  let drawnSettings: RustSettings | null = null;
  const push = <K extends keyof Pushes>(win: BrowserWindow | null, channel: K, value: Pushes[K]): void => {
    if (win && !win.isDestroyed()) win.webContents.send(channel, value);
  };
  let tray: Tray | null = null, tip = '';
  const store = new Store((s) => {
    const now = s.voice.waiting ? `${APP_NAME}. Say “Hey ${APP_NAME}”` : APP_NAME;
    if (tray && tip !== now) tray.setToolTip(tip = now);
    panel.push('state', s);
    push(settingsWindow, 'state', s);
    drawnSettings?.state();
    setup?.tell();
  });

  /** When the user last had it on the screen. */
  let used = Date.now();
  /** Something may stand in the text field. */
  let drafted = false;
  /** Nothing is going on that closing Glyphs would break off. */
  const free = (): boolean => {
    const s = store.get();
    return !engine.isRunning && s.voice.status === 'off' && !setup && s.local.status !== 'downloading' && s.claude.status !== 'installing' && s.claude.status !== 'signing-in';
  };
  const updater = new Updater({
    repo: '', version: app.getVersion(), dir: join(heavy, 'updates'), fetch: systemFetch,
    onState: (update) => store.update({ update }),
    auto: () => settings.get().autoUpdate,
    free,
    // A conversation is lost when it closes, so that one gets some time. A panel that is always there is no obstacle, as long as nothing is on it and nobody is at the computer.
    calm: () => {
      const s = store.get(), empty = !s.messages.length && !s.files.length;
      if (!free() || !arrived || settingsWindow || drawnSettings?.isOpen || desk.soon) return false;
      return panel.visible ? empty && !drafted && powerMonitor.getSystemIdleTime() > 180 : Date.now() - used > (empty ? 30_000 : 600_000);
    },
    visible: () => panel.visible,
    run: async () => { throw new Error('This copy was not installed.'); },
    ...options.update,
  });

  const isLinux = process.platform === 'linux';
  /** Programs cannot be started from inside the archive. */
  const helperPath = join(dist, 'helper.exe').replace('app.asar', 'app.asar.unpacked');
  const input: InputController = new InputController({
    settings: settings.get,
    desktop,
    hostPath: join(dist, 'input-host.cjs'), helperPath,
    ownPid: process.pid, panelPid: () => panel.pid,
    ...(isLinux && isWayland() && { token: { get: () => wayland!.token.get(), set: (t: string) => wayland!.token.set(t) }, clipboard: createPaste(), over: () => asking() }),
    onGlide: (to, ms, label) => overlays.send({ t: 'cursor', ...to, ms, label }),
    onPress: (at, count, button) => overlays.send({ t: 'press', ...at, count, button }),
    stepAside: (points) => panel.stepAside(points),
  });
  /** What a Wayland desktop lets us do. Null everywhere else. */
  const wayland: WaylandAccess | null = isLinux && isWayland() ? new WaylandAccess({ dir: dataDir, input, settings: settings.get, command: ownCommand, onOpen: () => toggle(), over: () => asking() }) : null;
  /** The desktop puts its question in front of this window. */
  const asking = (): string => {
    if (settingsWindow && !settingsWindow.isDestroyed() && settingsWindow.isVisible()) return `x11:${xid(settingsWindow).toString(16)}`;
    // Where nothing is asked, nobody should lose the window they are in.
    if (wayland!.asks) panel.show(true);
    return `x11:${xid(panel.page!).toString(16)}`;
  };
  const missingHere = (): string | null => wayland?.missing() ?? missingForControl();
  const permissions = (): PermissionInfo[] | Promise<PermissionInfo[]> => wayland?.list() ?? listPermissions();
  const onLayout = (rects: Rect[], focused: boolean): void => input.setZones(rects, focused);
  /** What is written in Rust: the panel, the eyes, and the ears with the voice. */
  const program = join(dist, 'glyphs-panel.exe').replace('app.asar', 'app.asar.unpacked');
  const inRust = process.platform === 'win32' && process.env.GLYPHS_SENSES !== 'page' && existsSync(program);
  const pages = (): Overlays => new Overlays(paths, roles, settings.get, desktop);
  const overlays: Overlays | RustOverlays = inRust ? new RustOverlays(program, settings.get, desktop, pages) : pages();
  const panel: Panel = new Panel({
    program,
    page: () => new PanelWindow(paths, roles, settings.get(), onLayout),
    state: store.get, settings: settings.get, onLayout,
    call: (channel, args) => void Promise.resolve().then(() => call('panel', channel, args)).catch((err: Error) => console.error('panel:', err.message)),
    onFile: (name, kind, data) => intake.file(name, kind, data),
    onFiles: (count) => void intake.end(count),
    onGlass: (glass) => store.update({ glass }),
  });
  store.update({ glass: panel.hasGlass, local: local.state, speaker: speaker.state, claude: claude.state, update: updater.state, installed: Boolean(options.uninstall) });

  /** Hidden windows start on first use. The microphone is opened by the voice window and by nothing else: while the key is held or the microphone button is on, and in the tray to wait for "Hey Glyphs". */
  const workers = new Map<WorkerRole, { win: BrowserWindow; calls: Promise<unknown> }>();
  function worker<T extends object>(role: WorkerRole): Promise<T> {
    const existing = workers.get(role);
    if (existing && !existing.win.isDestroyed()) return existing.calls as Promise<T>;
    const win = createWorkerWindow(paths, roles, role);
    const calls = new Promise<T>((resolve, reject) => {
      const onReady = (e: Electron.IpcMainEvent): void => {
        if (e.sender !== win.webContents) return;
        ipcMain.off('worker:ready', onReady);
        clearTimeout(timer);
        resolve(createRpc<T>(win.webContents, 'rpc', role === 'reader' ? 60_000 : undefined) as unknown as T);
      };
      const timer = setTimeout(() => {
        ipcMain.off('worker:ready', onReady);
        // The next time gets a new one. Kept, it would be the last word until Glyphs is started again.
        if (workers.get(role)?.win === win) workers.delete(role);
        win.destroy();
        reject(new Error(`The ${role} window did not start.`));
      }, 15_000);
      ipcMain.on('worker:ready', onReady);
    });
    win.webContents.on('render-process-gone', () => {
      if (workers.get(role)?.win === win) workers.delete(role);
      win.destroy();
      // Whoever still waits for an answer hears that there will be none.
      void calls.then((c) => (c as { dispose?: () => void }).dispose?.(), () => {});
      if (role === 'voice') voice.gone();
      else if (role === 'capture') perception.gone();
    });
    workers.set(role, { win, calls });
    return calls;
  }

  /** Electron keeps a page process ready in case there will be a page. It counts for as much as all of what is written in Rust, and the next page starts its own. */
  const tidy = (): void => {
    if (process.platform !== 'win32' || webContents.getAllWebContents().length) return;
    for (const m of app.getAppMetrics()) if (m.type === 'Tab') try { process.kill(m.pid); } catch { /* It has gone already. */ }
  };
  const tidying = setInterval(tidy, 30_000).unref();
  setTimeout(tidy, 8000).unref();

  /** It is only there while files are being read. */
  let shut: NodeJS.Timeout | undefined;
  const intake = new Intake({
    read: async (name, data) => {
      clearTimeout(shut);
      return (await worker<ReaderCalls>('reader')).read(name, data);
    },
    done: (given, problems) => {
      if (given.length || problems.length) api['files:add'](given, problems);
      clearTimeout(shut);
      shut = setTimeout(() => {
        workers.get('reader')?.win.destroy();
        workers.delete('reader');
      }, 10_000);
    },
  });

  const uiTree = new UiTreeService(join(dist, 'ui-host.cjs'), helperPath);
  let lifted = false;
  const covers = (): Rect[] => (lifted || input.covered || settings.get().privacy.visibleInRecordings ? [] : panel.rects.map((r) => desktop.rectToNative(r)));
  const eyes = process.platform === 'linux' ? new LinuxCapture({ path: join(dist, 'eyes-host.cjs'), own: () => (settings.get().privacy.visibleInRecordings ? [] : [panel.page!, ...overlays.all].filter((w) => w.isVisible()).map(xid)), covers, onGone: () => perception.gone(), ...(wayland && { source: () => input.screen(perception.working), closed: () => input.blind() }) }) : null;
  const sight = inRust ? new RustEyes(program, () => perception.gone()) : null;
  const look = async (): Promise<CaptureCalls> => {
    if (eyes) return eyes.prepare();
    if (sight?.works) try { return await sight.prepare(); } catch { /* The page, then. */ }
    return worker<CaptureCalls>('capture');
  };
  const perception: PerceptionService = new PerceptionService({
    settings: settings.get, desktop, input, uiTree, ownPid: process.pid,
    worker: look, direct: () => eyes !== null || sight?.works === true, tellWindow: wayland !== null,
    ...(wayland && { cover: {
      on: (b: Rect) => !input.covered && !settings.get().privacy.visibleInRecordings && panel.rects.some((r) => r.x < b.x + b.width && r.y < b.y + b.height && r.x + r.width > b.x && r.y + r.height > b.y),
      // Nothing is painted over then, because there is nothing.
      lift: async () => { const lower = await panel.lift(); lifted = true; return () => { lifted = false; lower(); }; },
    } }),
    onWatching: (watching) => store.update({ watching }),
  });

  const notice = (text: string, fix?: ChatMessage['fix']): void =>
    store.update({ messages: [...store.get().messages, { id: `n${Date.now()}`, role: fix ? 'error' : 'notice', text, fix } as const].slice(-80) });

  /** Says it once when the chosen model keeps the user waiting and another one would not. */
  const suggest = (): void => {
    const q = claude.quicker;
    if (!q || settings.get().claude.slow === q.as) return;
    settings.set({ claude: { slow: q.as } });
    say(`By the way: ${q.now} takes about ${q.seconds} seconds for each move with the effort you chose. ${q.name} with low effort is a lot quicker.`, 'quicker');
  };
  const say = (text: string, fix?: ChatMessage['fix']): void =>
    store.update({ messages: [...store.get().messages, { id: `s${Date.now()}`, role: 'agent', text, fix } as const].slice(-80) });

  const files = new Attachments((chips) => store.update({ files: chips }));

  /** Before there was a part in Rust, the page chose the microphone, by a number that means nothing to anybody else. */
  const asked = new Set<string>();
  const microphone = async (id: string): Promise<string> => {
    if (!id || id.startsWith('{') || asked.has(id)) return id.startsWith('{') ? id : '';
    asked.add(id);
    const page = await worker<VoiceCalls & { nameOf(o: { id: string }): Promise<string> }>('voice').catch(() => null);
    const name = (await page?.nameOf({ id }).catch(() => ''))?.replace(/ \((?:[\da-f]{4}:[\da-f]{4}|Bluetooth)\)$/i, ''), same = name && (await hears!.inputs()).find((i) => i.name === name);
    workers.get('voice')?.win.destroy();
    workers.delete('voice');
    if (same && settings.get().voice.microphone === id) settings.set({ voice: { microphone: same.id } });
    return same ? same.id : '';
  };
  const onVoice = (event: VoiceEvent): void => {
    if (event.t === 'level') panel.push('level', event.value);
    else voice.onEvent(event);
  };
  const hears = inRust ? new RustVoice({ path: program, file: options.sound, onEvent: onVoice, onGone: () => voice.gone(), chosen: microphone, page: () => worker<VoiceCalls>('voice') }) : null;

  /** At a start with its panel it is out of sight for a moment, and does not wait to be called. */
  let arrived = options.hidden === true;
  const voice: VoiceService = new VoiceService({
    settings: settings.get, state: store.get, update: store.update, model: {
      transcribe: (...a) => local.transcribe(...a),
      load: () => local.wake(),
      wake: () => {
        local.wake();
        if (natural()) speaker.wake(settings.get().voice.who, settings.get().voice.rate);
        wake();
      },
    },
    natural: {
      fits: (text) => natural() && store.get().speaker.status === 'ready' && isEnglish(text),
      say: (text, signal) => speaker.say(text, settings.get().voice.who, settings.get().voice.rate, signal),
    },
    hidden: () => arrived && !setup && !panel.visible,
    expect: (on) => perception.glance(on && canThink(store.get())),
    worker: () => (hears?.works ? Promise.resolve(hears) : worker<VoiceCalls>('voice')),
    ensureMicrophone: async () => {
      const status = (): string | undefined => listPermissions().find((p) => p.id === 'microphone')?.status;
      if (process.platform === 'darwin' && status() === 'unknown') await requestPermission('microphone');
      return status() !== 'denied';
    },
    hold: (on) => engine.hold(on),
    // It appears without taking the keyboard away from what the user is doing.
    onCall: () => panel.show(false),
    notice,
    onMessage: (text) => engine.send(text, files.take()),
    onIntent: (intent) => {
      const { approval, phase, question } = store.get();
      if (approval) {
        if (intent === 'no' || intent === 'stop') engine.approve(approval.id, false);
        // A misheard "yes" must not send an email. Consequential actions need a click.
        else if (intent === 'yes') notice('Press Allow to confirm. Spoken approval is not accepted.');
        return intent !== 'pause';
      }
      if (question && (intent === 'yes' || intent === 'no')) return false; // a normal answer
      if (intent === 'stop' && engine.isRunning) return engine.stop(), true;
      if (intent === 'pause' && engine.isRunning) return engine.pause(), true;
      if ((intent === 'resume' || intent === 'yes') && (phase === 'paused' || phase === 'user')) return engine.resume(), true;
      return false;
    },
  });

  panel.onVisible = () => {
    if (!panel.visible) perception.glance(false);
    else updater.look();
    arrived = true;
    used = Date.now();
    voice.attend();
  };

  const heldKey = (): string => talkKey(settings.get().voice.key, process.platform === 'darwin');
  const talk = new TalkKey({ keys: wayland ? wayland.keys(systemKeys()) : systemKeys(), key: heldKey, onPress: () => voice.press(), onRelease: () => void voice.release(), onCancel: () => voice.cancel() });

  const listenForKey = (): void => { if (options.registerShortcut !== false) talk.start(); };
  function followInstaller(path: string): void {
    setup?.end();
    talk.stop();
    const mine: Setup = new Setup(path, {
      state: store.get, settings: settings.get, set: (patch) => settings.set(patch),
      connect: () => void claude.connect(), cancel: () => claude.cancel(), getVoice: () => void local.install(),
      open: () => panel.show(true),
      onEnd: () => {
        if (setup !== mine) return;
        setup = null;
        listenForKey();
        voice.attend();
      },
    });
    setup = mine;
    voice.attend();
  }

  const apps = new AppLauncher({
    windows: async () => (await input.windows()).filter((w) => w.pid !== process.pid),
    focus: (id) => input.focusWindow(id),
    openUrl: (url) => shell.openExternal(url),
    openFolder: async (which) => {
      const problem = await shell.openPath(app.getPath(which));
      if (problem) throw new Error(problem);
    },
    ...options.launch,
  });
  const reveal = wayland ? createReveal({ win: panel.page!, ownPid: process.pid, title: APP_NAME, windows: () => input.windows(), focus: (id) => input.focusWindow(id) }) : undefined;
  if (reveal) panel.onFront = () => void reveal();
  const engine: AgentEngine = new AgentEngine({
    settings: settings.get, state: store.get, update: store.update,
    claude: {
      next: (...a) => claude.next(...a),
      settled: () => claude.settled(),
      rest: () => {
        claude.rest();
        suggest();
      },
    },
    perception, input, apps, overlay: overlays, speech: voice, journal, ...(reveal && { reveal }),
    routines, timers: { hear: (text) => desk.timers.hear(text), drop: (id) => desk.timers.drop(id) },
    system: (process.platform === 'win32' ? windowsSystem : unixSystem)((which) => app.getPath(which)),
    trouble: (err) => journal.trouble(err),
    teach: (lesson) => settings.set({ lessons: learn(settings.get().lessons, lesson) }),
  });

  /** What has its time. It comes up without taking the keyboard away from what the user is doing. */
  const desk: TimerDesk = new TimerDesk({
    dir: dataDir,
    busy: () => !free() || powerMonitor.getSystemIdleState(60) === 'locked',
    tell: (text, rings) => {
      panel.show(false);
      say(text, 'hush');
      journal.write({ kind: 'answer', text });
      voice.announce(text, rings);
    },
    run: (task) => {
      const missing = missingHere();
      panel.show(false);
      notice(missing ?? `It is time for this: ${task}`, missing ? 'permissions' : undefined);
      if (missing) return;
      voice.announce('', 1);
      engine.begin(task);
    },
  });

  input.on('takeover', () => engine.userTookOver());
  input.on('panic', () => engine.stop('Stopped with Esc Esc.'));
  input.on('crashed', () => engine.isRunning && engine.stop('Input control stopped.'));
  input.on('yield', (on) => {
    if (!engine.isRunning) return;
    overlays.send({ t: 'mode', mode: on ? 'yielding' : 'working' });
    if (on) store.update({ phase: 'yielding', status: 'Giving you the mouse' });
  });

  // ---- Settings window -------------------------------------------------------------------
  function openSettings(section?: string): void {
    if (drawnSettings && !settingsWindow && section !== 'welcome') drawnSettings.show(section);
    else openPage(section);
  }
  function openPage(section?: string): void {
    if (!settingsWindow || settingsWindow.isDestroyed()) {
      settingsWindow = createSettingsWindow(paths, roles, panel.hasGlass, section);
      const win = settingsWindow;
      win.once('ready-to-show', () => win.show());
      win.once('closed', () => { settingsWindow = null; });
      return;
    }
    if (settingsWindow.isMinimized()) settingsWindow.restore();
    settingsWindow.show();
    settingsWindow.focus();
    if (section) push(settingsWindow, 'section', section);
  }

  // ---- IPC ----------------------------------------------------------------------------------
  const api: { [K in keyof Api]: (...args: Parameters<Api[K]>) => ReturnType<Api[K]> | Promise<ReturnType<Api[K]>> } = {
    'app:state': () => store.get(),
    'app:quit': () => app.quit(),
    'app:uninstall': (all) => void Promise.resolve(options.uninstall?.(all === true, { settings: dataDir, downloads: heavy })).catch(() => openSettings('app')),
    'app:welcomed': () => {
      settings.set({ welcomed: true });
      settingsWindow?.close();
    },
    'agent:send': (text) => {
      drafted = false;
      voice.typed();
      const missing = missingHere();
      if (missing) return notice(missing, 'permissions');
      panel.setFocusable(false);
      engine.send(String(text).slice(0, 8000), files.take());
    },
    'agent:stop': () => engine.stop(),
    'agent:pause': () => engine.pause(),
    'agent:resume': () => engine.resume(),
    'agent:approve': (id, yes) => engine.approve(String(id), yes === true),
    'agent:answer': (id, text) => engine.answer(String(id), String(text).slice(0, 2000)),
    'agent:new': () => engine.newConversation(),
    'voice:toggle': () => voice.toggle(),
    'voice:hush': () => voice.hush(),
    'panel:layout': (solid, glass) => panel.setLayout(solid, glass),
    'panel:typing': (focused) => {
      if (focused) {
        panel.setFocusable(true);
        panel.front();
        // Starting it takes a moment, less than typing a request does.
        wake();
      } else if (engine.isRunning) panel.setFocusable(false);
    },
    'panel:writing': () => {
      drafted = true;
      perception.glance(canThink(store.get()));
    },
    'panel:grab': () => panel.grab(),
    'panel:drag': (dx, dy) => panel.drag(Number(dx) || 0, Number(dy) || 0),
    'panel:drop': () => panel.drop(),
    'files:add': (given, problems) => {
      const told = [...problems.map((p) => String(p).slice(0, 300)), files.add(given)];
      const text = told.filter(Boolean).slice(0, 4).join('\n');
      if (text) notice(text);
    },
    'files:remove': (id) => files.remove(String(id)),
    'panel:hide': () => {
      panel.hide();
      voice.hush();
      voice.stop();
    },
    'settings:open': (section) => openSettings(section),
    'settings:get': () => settings.get(),
    'settings:set': (patch) => settings.set(patch),
    'local:install': () => void local.install(),
    'local:pause': () => local.pause(),
    'local:remove': () => {
      voice.stop();
      speaker.remove();
      local.remove();
    },
    'voice:sample': () => voice.sample(),
    'voice:inputs': async () => {
      if (!hears?.works) return null;
      await microphone(settings.get().voice.microphone);
      return hears.inputs().catch(() => null);
    },
    'claude:connect': () => void claude.connect(),
    'claude:cancel': () => claude.cancel(),
    'claude:quicker': () => {
      const { quickest } = claude;
      if (!quickest) return;
      settings.set({ claude: { model: quickest.id, effort: 'low' } });
      say(`Done, from now on it is ${quickest.name} with low effort.`);
    },
    'claude:disconnect': async () => {
      engine.stop();
      await claude.disconnect();
    },
    'update:check': () => void updater.check(true),
    'update:install': () => void updater.install(),
    'permissions:list': () => permissions(),
    'permissions:request': (id) => wayland?.request(id) ?? requestPermission(id),
    'displays:list': () => desktop.displays().map((d, i) => ({ id: String(d.id), label: desktop.label(d), primary: i === 0 })),
    'memory:list': () => sayRoutines(routines),
    'memory:forget': (ask) => {
      if (typeof ask === 'string') routines.drop(ask);
      else routines.clear();
      return sayRoutines(routines);
    },
    'timers:list': () => desk.said,
    'timers:remove': (id) => {
      desk.timers.drop(String(id));
      return desk.said;
    },
    'history:clear': () => journal.clear(),
    'history:open': async () => {
      mkdirSync(journal.dir, { recursive: true });
      await shell.openPath(journal.dir);
    },
  };

  function call(role: Role | undefined, channel: string, args: unknown): unknown {
    if (!role || !ALLOWED[role].test(channel) || !Object.hasOwn(api, channel)) throw new Error(`Not allowed: ${channel}`);
    return (api[channel as keyof Api] as (...a: unknown[]) => unknown)(...(Array.isArray(args) ? args as unknown[] : []));
  }
  if (inRust) {
    drawnSettings = new RustSettings(program, {
      state: store.get, settings: settings.get,
      call: async (channel, args) => call('settings', channel, args),
      onLesson: (lesson) => settings.set({ lessons: learn(settings.get().lessons, lesson) }),
      onEnd: openPage,
    });
  }
  ipcMain.handle('call', async (e, channel: string, args: unknown[]) => {
    const fromUs = e.senderFrame?.url.startsWith(`${ORIGIN}/`) && e.senderFrame === e.sender.mainFrame;
    return call(fromUs ? roles.of(e.sender.id) : undefined, channel, args);
  });
  ipcMain.on('worker:event', (e, event: VoiceEvent) => {
    if (roles.of(e.sender.id) === 'voice') onVoice(event);
  });

  // ---- Reacting to settings --------------------------------------------------------------------
  const applyTheme = (): void => {
    nativeTheme.themeSource = settings.get().theme;
  };
  const toggle = (): void => {
    if (engine.isRunning) return engine.stop();
    if (panel.visible && panel.focused) return panel.hide();
    panel.show(true);
  };
  const bindShortcut = (): void => {
    if (options.registerShortcut === false) return;
    globalShortcut.unregisterAll();
    const { shortcut } = settings.get();
    if (shortcut && !globalShortcut.register(shortcut, toggle)) notice(`The shortcut ${shortcut.replace('CommandOrControl', process.platform === 'darwin' ? 'Cmd' : 'Ctrl')} is used by another app. Choose a different one in Settings.`);
  };
  applyTheme();
  nativeTheme.on('updated', () => {
    panel.look();
    drawnSettings?.look();
    if (process.platform !== 'darwin' && settingsWindow && !settingsWindow.isDestroyed()) settingsWindow.setTitleBarOverlay(titleBar(nativeTheme.shouldUseDarkColors));
  });
  settings.onChange((now, before) => {
    panel.push('settings', now);
    push(settingsWindow, 'settings', now);
    drawnSettings?.settings();
    if (now.motion !== before.motion) drawnSettings?.look();
    if (now.theme !== before.theme) applyTheme();
    if (now.claude.model !== before.claude.model || now.claude.effort !== before.claude.effort) claude.changed();
    if (now.shortcut !== before.shortcut) bindShortcut();
    if (now.shortcut !== before.shortcut || now.voice.key !== before.voice.key) void wayland?.changed().catch(() => {});
    if (now.autoUpdate !== before.autoUpdate) void updater.changed();
    if (now.startup !== before.startup) options.onStartup?.(now.startup, true);
    if (now.voice.wake !== before.voice.wake || now.voice.microphone !== before.voice.microphone || now.voice.noise !== before.voice.noise) voice.attend();
    if (now.voice.who !== before.voice.who || now.voice.speak !== before.voice.speak || now.voice.language !== before.voice.language) getSpeaker();
    if (now.voice.key !== before.voice.key) input.setTalkKey(keyNumber(heldKey()));
    if (now.ink !== before.ink || now.cursorInk !== before.cursorInk || now.motion !== before.motion) overlays.send({ t: 'style', ink: now.ink, cursorInk: now.cursorInk, motion: now.motion });
    if (now.privacy.visibleInRecordings !== before.privacy.visibleInRecordings) {
      panel.protect(!now.privacy.visibleInRecordings);
      overlays.protect(!now.privacy.visibleInRecordings);
    }
  });

  // ---- Tray -----------------------------------------------------------------------------------------
  const icon = nativeImage.createFromPath(join(dist, 'assets', process.platform === 'darwin' ? 'trayTemplate.png' : 'tray.png'));
  tray = new Tray(icon);
  tray.setToolTip(tip = APP_NAME);
  tray.setContextMenu(Menu.buildFromTemplate([
    { label: `Show ${APP_NAME}`, click: () => panel.show(true) },
    { label: 'Settings', click: () => openSettings() },
    { type: 'separator' },
    { label: 'Stop the current task', click: () => engine.stop() },
    { label: 'Quit', click: () => app.quit() },
  ]));
  tray.on('click', () => panel.show(true));

  // After it has slept, an open microphone often gives nothing anymore, and connections are gone.
  const awake = (): void => {
    voice.renew(1500);
    claude.renew();
    desk.start();
    setTimeout(() => updater.look(), 15_000).unref(); // the network takes a moment
    setTimeout(getSpeaker, 20_000).unref();
  };
  const unlocked = (): void => voice.renew(500);
  powerMonitor.on('resume', awake);
  powerMonitor.on('unlock-screen', unlocked);

  app.on('before-quit', () => {
    clearInterval(tidying);
    powerMonitor.off('resume', awake);
    powerMonitor.off('unlock-screen', unlocked);
    const last = setup;
    setup = null;
    last?.end();
    updater.stop();
    desk.stop();
    talk.stop();
    engine.stop();
    panel.stop();
    wayland?.stop();
    input.dispose();
    uiTree.stop();
    eyes?.dispose();
    sight?.dispose();
    if (overlays instanceof RustOverlays) overlays.dispose();
    drawnSettings?.close();
    hears?.dispose();
    speaker.stop();
    local.stop();
    claude.cancel();
    claude.stop();
  });
  app.on('will-quit', () => globalShortcut.unregisterAll());

  bindShortcut();
  void wayland?.start().catch(() => {});
  input.setTalkKey(keyNumber(heldKey()));
  if (options.installer) followInstaller(options.installer);
  else listenForKey();
  // Windows needs a moment to list what is installed. Asked now, nobody has to wait for it later.
  void apps.apps();
  voice.refresh();
  options.onStartup?.(settings.get().startup, false);
  updater.start();
  // What came due while the computer was off is told once the panel is ready.
  setTimeout(() => desk.start(), 3000).unref();
  // What broke off, for example without a network, carries on by itself.
  setTimeout(getSpeaker, 20_000).unref();
  if (!options.dataDir) setTimeout(() => void local.renew(), 30_000).unref();
  setInterval(getSpeaker, 15 * 60_000).unref();
  if (options.welcome && !options.hidden && !settings.get().welcomed) {
    openSettings('welcome');
    // Closing it means that it can wait. It comes back the next time.
    settingsWindow!.once('closed', () => panel.show(true));
  } else if (!options.hidden) void panel.ready.then(() => panel.show(true));

  /** Begins to listen, or ends it, for desktops that start a command when a key is pressed. */
  const talkOnce = (): void => {
    panel.show(false);
    voice.toggle();
  };
  return { engine, voice, talk, talkOnce, wayland, input, perception, overlays, panel, settings, store, local, claude, updater, desk, known, desktop, openSettings, toggle, look, hears, worker, followInstaller, getSettingsWindow: () => settingsWindow, drawnSettings };
}
