import { useCallback, useEffect, useLayoutEffect, useRef, useState, type ReactNode } from 'react';
import { createRoot } from 'react-dom/client';
import { LIMITS, type Chip, type Given } from '../../shared/files.ts';
import { clock, type AppState, type ChatMessage, type UpdateState } from '../../shared/state.ts';
import { APP_NAME } from '../../shared/brand.ts';
import { talkKey, talkKeyName } from '../../shared/talk.ts';
import { Menu } from '../menu.tsx';
import { Digits, Dissolve, Glow, Reveal, shake, Swap, Tick } from '../motion.tsx';
import { bridge, Icon, mac, send, useAppState, useLatest, useSettings, wayland } from '../shared.tsx';
import { readGiven } from './read.ts';
import { useSurface } from './surface.ts';
import { Wave } from './wave.tsx';

const FIX_LABEL = { model: 'Connect Claude', permissions: 'Open permissions', voice: 'Open voice settings', teach: 'See what you taught me', quicker: 'Switch to the quick one', undo: 'Undo', timers: 'See all of them', hush: 'Stop the sound' } as const;

function Files({ files, onRemove }: { files: Chip[]; onRemove?: (id: string) => void }) {
  return (
    <div className="files">
      {files.map((f) => (
        <span key={f.id} className="file" title={f.name}>
          {f.thumb ? <img src={f.thumb} alt="" draggable={false} /> : <Icon name="doc" size={17} />}
          <span>{f.name}</span>
          {onRemove && <button aria-label={`Remove ${f.name}`} title="Remove" onClick={() => onRemove(f.id)}><Icon name="close" size={14} /></button>}
        </span>
      ))}
    </div>
  );
}

function Message({ m, idle, seen, onFix }: { m: ChatMessage; /** Its button has nothing to do anymore. */ idle: boolean; seen: Set<string>; onFix: (fix: NonNullable<ChatMessage['fix']>) => void }) {
  // Only what is said now moves. Reopening the conversation does not replay it.
  const [fresh] = useState(() => !seen.has(m.id));
  useEffect(() => { seen.add(m.id); }, [seen, m.id]);
  return (
    <div className={`msg ${m.role} ${fresh ? 'fresh' : ''}`}>
      {m.files && <Files files={m.files} />}
      {fresh && m.role === 'agent' ? <Reveal text={m.text} /> : m.text}
      {m.fix && !idle && <button className="link" onClick={() => onFix(m.fix!)}>{FIX_LABEL[m.fix]}</button>}
    </div>
  );
}

/** True for a moment after a task ends by itself, not after a stop or an error. */
function useJustFinished(s: AppState): boolean {
  const [done, setDone] = useState(false);
  const was = useRef(s.phase);
  useEffect(() => {
    const ended = was.current !== 'idle' && s.phase === 'idle';
    was.current = s.phase;
    if (s.phase !== 'idle') return setDone(false);
    if (!ended || s.messages.at(-1)?.role !== 'agent') return;
    setDone(true);
    const t = setTimeout(() => setDone(false), 1900);
    return () => clearTimeout(t);
  }, [s.phase]);
  return done;
}

/** One press and a sign-in, and it is ready. Shown until then. */
function Connect({ claude: { status, done, total, error } }: { claude: AppState['claude'] }) {
  const mb = (bytes: number): string => `${Math.round(bytes / 1e6)} MB`;
  if (status === 'unsupported') return <section className="ask"><h2>There is no Claude for this kind of computer.</h2></section>;
  const loading = status === 'installing', signing = status === 'signing-in';
  return (
    <section className="ask" aria-label="Connect Claude">
      <h2>{signing ? 'Sign in with your browser' : loading ? 'Getting Claude' : 'Connect your Claude plan'}</h2>
      <p>
        {signing ? 'Finish on the page from Anthropic that just opened. The rest happens by itself.'
          : loading ? `${mb(done)} of ${mb(total)}. The sign-in opens after that.`
          : `It does the thinking for ${APP_NAME}. What you ask, the files you give it, and pictures of your screen during a task go to Anthropic.${status === 'absent' ? ` Gets ${mb(total)} once.` : ''}`}
      </p>
      {loading && <div className="progress" role="progressbar" aria-label="Download" aria-valuemin={0} aria-valuemax={100} aria-valuenow={Math.floor((done / total) * 100)}><i style={{ transform: `scaleX(${done / total})` }} /></div>}
      {error && !loading && !signing && <p className="bad" role="alert">{error}</p>}
      <div className="row">
        {loading || signing
          ? <button className="quiet" onClick={() => send('claude:cancel')}>Cancel</button>
          : <button className="primary connect" onClick={() => send('claude:connect')}>{status === 'absent' ? 'Connect' : 'Sign in'}</button>}
      </div>
    </section>
  );
}

/** A new version: how far it is, and one press to have it now instead of when Glyphs is not in use. */
function Update({ u: { status, next, done, total, error }, talking }: { u: UpdateState; talking: boolean }) {
  if (!['found', 'loading', 'ready', 'installing'].includes(status)) return null;
  const loading = status === 'loading', installing = status === 'installing', part = loading && total ? Math.floor((done / total) * 100) : 0;
  const what = `${APP_NAME} ${next}`;
  const title = error ? `${error.replace(/\.?$/, '.')} Opens Settings` : installing ? `Installing ${what}` : loading ? `Getting ${what}, ${part}%. Press to install it as soon as it is here` : `Update to ${what}. It takes a few seconds${talking ? ', and this conversation ends' : ''}`;
  return (
    <button className={`icon update ${error ? 'failed' : status}`} style={{ '--part': `${installing ? 25 : part}%` } as React.CSSProperties} title={title} aria-label={error ? 'The update did not work. See more in Settings' : installing ? title : `Update to ${what}`} disabled={installing}
      onClick={() => (error ? send('settings:open', 'updates') : send('update:install'))}>
      <i aria-hidden="true" />
      <Icon name="down" size={16} />
    </button>
  );
}

function Panel({ s, held, setModel }: { s: AppState; held: string; setModel: (model: string) => void }) {
  const [draft, setDraft] = useState('');
  const [sent, setSent] = useState<{ text: string; n: number; width: number } | null>(null);
  /** Between pressing Send and the first sign of life. Without it the resting buttons would flash by. */
  const [handing, setHanding] = useState(false);
  const root = useRef<HTMLElement>(null);
  const body = useRef<HTMLDivElement>(null);
  const input = useRef<HTMLTextAreaElement>(null);
  const chooser = useRef<HTMLInputElement>(null);
  /** Something is being dragged over the panel. */
  const [offered, setOffered] = useState(false);
  const log = useRef<HTMLDivElement>(null);
  const [seen] = useState(() => new Set(s.messages.map((m) => m.id)));
  const presence = useSurface(root, body);
  const finished = useJustFinished(s);
  const running = s.phase !== 'idle';
  const waiting = s.phase === 'user' || s.phase === 'paused';
  const listening = s.voice.status !== 'off';
  /** The microphone is open, or about to be. */
  const recording = listening && s.voice.status !== 'transcribing';
  /** At its limit it can still open things. */
  const ready = ['ready', 'checking'].includes(s.claude.status);
  const setUp = (): void => shake(root.current!.querySelector('.connect'));

  /** Where the mouse took hold of the panel, and whether it has moved away since. */
  const drag = useRef<{ x: number; y: number; moving: boolean } | null>(null);
  const dragged = useRef(false);
  /** When it was last told that a request is being written. */
  const wrote = useRef(0);

  const focusInput = useCallback(() => input.current?.focus(), []);
  useEffect(() => bridge.on('focus', focusInput), [focusInput]);

  // ---- Keep the newest message in view, unless the user scrolled up ------------------
  const pinned = useRef(true);
  useLayoutEffect(() => {
    if (log.current && pinned.current) log.current.scrollTop = log.current.scrollHeight;
  }, [s.messages, s.plan, s.approval, s.question]);

  // ---- Keyboard ------------------------------------------------------------------------
  const latest = useLatest({ s, draft });
  useEffect(() => {
    const onKey = (e: KeyboardEvent): void => {
      if (e.key !== 'Escape') return;
      const { s, draft } = latest.current;
      if (s.phase !== 'idle') send('agent:stop');
      else if (draft) setDraft('');
      else if (s.files.length) for (const f of s.files) send('files:remove', f.id);
      else send('panel:hide');
    };
    window.addEventListener('keydown', onKey);
    return () => window.removeEventListener('keydown', onKey);
  }, [latest]);

  useEffect(() => setHanding(false), [s.phase, s.messages]);
  useEffect(() => {
    if (!handing) return;
    const t = setTimeout(() => setHanding(false), 1000);
    return () => clearTimeout(t);
  }, [handing]);

  const submit = (text = draft): void => {
    if (!text.trim() && !s.files.length) return;
    if (!ready) return setUp();
    pinned.current = true;
    if (text) setSent({ text, n: Date.now(), width: input.current?.offsetWidth ?? 0 });
    setHanding(true);
    setDraft('');
    input.current?.blur();
    if (s.question && !s.files.length) send('agent:answer', s.question.id, text);
    else send('agent:send', text);
  };

  // ---- Files and pictures: dropped, pasted or chosen ----------------------------------------
  const give = useCallback(async (files: File[]): Promise<void> => {
    if (!files.length) return;
    const given: Given[] = [];
    const problems = files.length > LIMITS.files ? [`Glyphs takes ${LIMITS.files} files at a time. The others were left out.`] : [];
    for (const f of files.slice(0, LIMITS.files)) {
      try {
        given.push(await readGiven(f));
      } catch (e) {
        problems.push((e as Error).message);
      }
    }
    send('files:add', given, problems);
  }, []);
  useEffect(() => {
    const has = (e: DragEvent): boolean => Boolean(e.dataTransfer?.types.includes('Files'));
    const over = (e: DragEvent): void => {
      if (!has(e)) return;
      e.preventDefault();
      e.dataTransfer!.dropEffect = 'copy';
      setOffered(true);
    };
    const leave = (e: DragEvent): void => { if (!e.relatedTarget) setOffered(false); };
    const drop = (e: DragEvent): void => {
      setOffered(false);
      if (!has(e)) return;
      e.preventDefault();
      void give([...e.dataTransfer!.files]);
    };
    window.addEventListener('dragover', over);
    window.addEventListener('dragleave', leave);
    window.addEventListener('drop', drop);
    return () => {
      window.removeEventListener('dragover', over);
      window.removeEventListener('dragleave', leave);
      window.removeEventListener('drop', drop);
    };
  }, [give]);

  // ---- Dragging by anything but text, buttons included -----------------------------------
  const onPointerDown = (e: React.PointerEvent): void => {
    dragged.current = false;
    if (e.button !== 0 || (e.target as Element).closest('.log, blockquote, .menu') || (draft && e.target === input.current)) return;
    drag.current = { x: e.screenX, y: e.screenY, moving: false };
  };
  // Heard by the whole window: one quick jerk and the mouse is no longer over the panel.
  useEffect(() => {
    const drop = (): void => {
      if (drag.current?.moving) send('panel:drop');
      drag.current = null;
      root.current?.classList.remove('dragging');
    };
    const onPointerMove = (e: PointerEvent): void => {
      const d = drag.current;
      if (!d) return;
      if (!(e.buttons & 1)) return drop();
      const dx = e.screenX - d.x, dy = e.screenY - d.y;
      if (!d.moving) {
        // A click is never perfectly still.
        if (Math.hypot(dx, dy) < 4) return;
        d.moving = dragged.current = true;
        root.current!.setPointerCapture(e.pointerId);
        root.current!.classList.add('dragging');
        send('panel:grab');
      }
      send('panel:drag', dx, dy);
    };
    window.addEventListener('pointermove', onPointerMove);
    window.addEventListener('pointerup', drop);
    window.addEventListener('pointercancel', drop);
    return () => {
      window.removeEventListener('pointermove', onPointerMove);
      window.removeEventListener('pointerup', drop);
      window.removeEventListener('pointercancel', drop);
    };
  }, []);

  // ---- What there is to say ----------------------------------------------------------------
  const hasLog = s.messages.length > 0 || s.plan.length > 0;
  const statusText =
    s.voice.status === 'starting' ? 'Starting the microphone'
    : s.voice.caption || (s.voice.status === 'transcribing' ? 'Writing that down' : listening ? 'Listening' : s.status);
  const busy = s.phase === 'thinking' || s.voice.status === 'transcribing' || s.voice.status === 'starting';
  const placeholder = offered ? 'Drop it here'
    : !ready ? 'Connect Claude to start'
    : s.claude.until > Date.now() && !running ? `Limit until ${clock(s.claude.until)}`
    : s.files.length ? 'What about it?'
    : s.question ? 'Type your answer'
    : running ? 'Change direction'
    : recording ? 'Speak now'
    : hasLog ? 'What next?'
    : 'What should I do?';
  const sending = Boolean(draft.trim()) || s.files.length > 0 || handing;
  const meter = s.task && running && s.task.steps > 0 && (
    <span className="meter">
      <Digits text={`Step ${s.task.steps}`} />
    </span>
  );

  const conversation = hasLog && (
    <div
      className="log" ref={log} role="log" aria-live="polite"
      onScroll={(e) => { const t = e.currentTarget; pinned.current = t.scrollHeight - t.scrollTop - t.clientHeight < 24; }}
    >
      <div className="rows">
        {s.messages.map((m, i) => <Message key={m.id} m={m} idle={m.fix === 'undo' ? running || i < s.messages.length - 1 : m.fix === 'hush' && !(s.voice.speaking && i === s.messages.length - 1)} seen={seen} onFix={(f) => (f === 'model' ? send('claude:connect') : f === 'undo' ? send('agent:send', 'Undo what you just did') : f === 'quicker' ? send('claude:quicker') : f === 'hush' ? send('voice:hush') : send('settings:open', f))} />)}
        {s.plan.length > 0 && (
          <ol className="plan" aria-label="Steps">
            {s.plan.map((p, i) => <li key={i} className={p.status}><i aria-hidden="true">{p.status === 'done' && <Tick size={13} />}</i>{p.title}<span className="sr"> {p.status}</span></li>)}
          </ol>
        )}
      </div>
    </div>
  );

  const approval = s.approval && (
    <section className="ask" role="alertdialog" aria-label="Approval needed">
      <h2>{s.approval.action}?</h2>
      <p>{s.approval.reason}</p>
      {s.approval.detail && <blockquote>{s.approval.detail}</blockquote>}
      <div className="row">
        <button className="primary" onClick={() => send('agent:approve', s.approval!.id, true)}>Allow</button>
        <button className="quiet" onClick={() => send('agent:approve', s.approval!.id, false)}>Don’t allow</button>
      </div>
    </section>
  );

  let status: ReactNode = null;
  if (running || listening) {
    status = (
      <div className="status">
        <Swap id={s.voice.caption ? 'caption' : statusText} kind="text" className="live">
          <span className={s.voice.caption ? 'caption' : busy ? 'shimmer' : ''} aria-live="polite">{statusText}</span>
        </Swap>
        {recording && <Wave />}
        {waiting
          ? <button className="primary small" onClick={() => send('agent:resume')}>{s.phase === 'user' ? 'Hand back' : 'Resume'}</button>
          : meter}
      </div>
    );
  } else if (finished) status = <div className="status"><span className="seal"><Tick size={13} /></span><span className="live">Done</span></div>;

  // The current ones, and an older one only while it is in use. All of them are in Settings.
  const model = s.claude.models.find((m) => m.id === s.claude.model);
  const models = model && ready && !running && (
    <span onPointerDown={() => send('panel:typing', true)}>
      <Menu
        id="model" label="Model" short={model.older ? model.name : model.name.split(' ')[0]!} value={model.id} set={setModel}
        choices={s.claude.models.filter((m) => !m.older || m === model).map((m) => [m.id, m.name] as const)}
      />
    </span>
  );

  // The rightmost control is always the one that matters now.
  const controls = sending ? (
    <>
      {models}
      <button className="icon go" aria-label="Send" title="Send" onClick={() => submit()}><Icon name="send" /></button>
    </>
  ) : running ? (
    <>
      {!waiting && s.phase !== 'approval' && s.phase !== 'question' && (
        <button className="icon" aria-label="Pause" title="Pause" onClick={() => send('agent:pause')}><Icon name="pause" /></button>
      )}
      <button className="stop" title={wayland ? 'Stop. Any key takes control at once' : 'Stop. Esc twice works anywhere'} onClick={() => send('agent:stop')}><i aria-hidden="true" />Stop</button>
    </>
  ) : (
    <>
      {hasLog && <button className="icon" aria-label="New conversation" title="New conversation" onClick={() => send('agent:new')}><Icon name="plus" /></button>}
      {models}
      <Update u={s.update} talking={hasLog} />
      <button className="icon" aria-label="Settings" title="Settings" onClick={() => send('settings:open')}><Icon name="gear" /></button>
      <button className="icon" aria-label="Close" title="Close. Glyphs waits in the system tray" onClick={() => send('panel:hide')}><Icon name="close" /></button>
    </>
  );

  return (
    <div className="stage">
      <main
        ref={root} className={`panel rim ${presence} ${s.glass ? '' : 'opaque'} ${offered ? 'offered' : ''}`}
        onPointerDown={onPointerDown}
        onClickCapture={(e) => { if (dragged.current) e.stopPropagation(); }}
      >
        <i className="grip" aria-hidden="true" />
        <Glow on={s.phase === 'thinking' || s.phase === 'acting'} />
        <div ref={body} className="body">
          <Swap id={hasLog ? 'log' : ''} kind="block">{conversation}</Swap>
          <Swap id={ready ? '' : s.claude.status} kind="block">{!ready && <Connect claude={s.claude} />}</Swap>
          <Swap id={s.approval?.id ?? ''} kind="block">{approval}</Swap>
          {s.question && s.question.options.length > 0 && (
            <div className="row options">
              {s.question.options.map((o) => <button key={o} className="quiet" onClick={() => send('agent:answer', s.question!.id, o)}>{o}</button>)}
            </div>
          )}
          <Swap id={status ? 'status' : ''} kind="block">{status}</Swap>

          <Swap id={s.files.length ? 'files' : ''} kind="block">{s.files.length > 0 && <Files files={s.files} onRemove={(id) => send('files:remove', id)} />}</Swap>

          <div className="bar">
            <button
              className={`icon mic ${recording ? 'on' : ''}`} aria-pressed={recording}
              aria-label={recording ? 'Done speaking' : 'Talk'} title={recording ? 'Press when you are done speaking' : `Talk. Or hold ${held} in any app`}
              onClick={() => send('voice:toggle')}
            >
              <Icon name="mic" />
            </button>
            <button
              className="icon" aria-label="Add files or pictures" title="Add files or pictures. Dropping and pasting them works too"
              onClick={() => { send('panel:typing', true); chooser.current!.click(); }}
            >
              <Icon name="clip" />
            </button>
            <input ref={chooser} type="file" multiple hidden onChange={(e) => { void give([...e.target.files!]); e.target.value = ''; }} />
            <div className="entry">
              <textarea
                ref={input} rows={1} value={draft} placeholder={placeholder} aria-label="Message"
                onPointerDown={() => { send('panel:typing', true); if (!ready) setUp(); }}
                onFocus={() => send('panel:typing', true)}
                onBlur={() => send('panel:typing', false)}
                onChange={(e) => {
                  setDraft(e.target.value);
                  // Everything is made ready meanwhile, so that it can begin at once.
                  if (!e.target.value.trim() || Date.now() - wrote.current < 5000) return;
                  wrote.current = Date.now();
                  send('panel:writing');
                }}
                onPaste={(e) => {
                  const { files } = e.clipboardData;
                  // A copied table comes as text and as a picture of it. The text is worth more.
                  if (!files.length || e.clipboardData.getData('text/plain')) return;
                  e.preventDefault();
                  void give([...files]);
                }}
                onKeyDown={(e) => {
                  if (e.key === 'Enter' && !e.shiftKey && !e.nativeEvent.isComposing) {
                    e.preventDefault();
                    submit();
                  }
                }}
              />
              {/* The visible hint; the real placeholder is there for screen readers. */}
              <div className="hint" aria-hidden="true">
                <Swap id={draft || handing ? '' : placeholder} kind="text">{draft || handing ? null : placeholder}</Swap>
              </div>
              {sent && <Dissolve key={sent.n} text={sent.text} width={sent.width} onDone={() => setSent(null)} />}
            </div>
            <Swap id={sending ? 'send' : running ? 'run' : 'rest'} kind="icon" className="controls">{controls}</Swap>
          </div>
        </div>
      </main>
    </div>
  );
}

function App() {
  const state = useAppState();
  const [settings, save] = useSettings(); // also for the accent colour and whether things move
  return state && <Panel s={state} held={talkKeyName(talkKey(settings?.voice.key ?? '', mac), mac)} setModel={(model) => void save({ claude: { model } })} />;
}

createRoot(document.getElementById('root')!).render(<App />);
