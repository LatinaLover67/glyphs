import { createContext, useContext, useEffect, useId, useRef, useState, type ReactNode } from 'react';
import { createRoot } from 'react-dom/client';
import { learn } from '../../services/agent/lessons.ts';
import { APP_NAME } from '../../shared/brand.ts';
import type { DisplayInfo, Known, Planned, PermissionInfo } from '../../shared/ipc.ts';
import { CATEGORY_LABEL, VOICES, type Settings } from '../../shared/settings.ts';
import { clock, updateWaits, type ClaudeState, type LocalState, type SpeakerState, type UpdateState } from '../../shared/state.ts';
import { TALK_KEY, talkKey, talkKeyName } from '../../shared/talk.ts';
import { Menu, type Choice } from '../menu.tsx';
import { shake } from '../motion.tsx';
import { bridge, Icon, mac, send, useAppState, useSettings, windows } from '../shared.tsx';

type Save = (patch: unknown) => Promise<void>;
interface Props { s: Settings; save: Save }

const SECTIONS = [['model', 'Claude'], ['teach', 'Teach'], ['voice', 'Voice'], ['control', 'Control'], ['privacy', 'Privacy'], ['app', 'App']] as const;

/** The place that was asked for last. A fold with that name opens by itself. */
const Asked = createContext<{ id: string } | null>(null);

// ---- Building blocks ------------------------------------------------------------------

function Section({ id, title, children }: { id: string; title: string; children: ReactNode }) {
  return <section id={id} aria-labelledby={`${id}-title`}><h2 id={`${id}-title`}>{title}</h2>{children}</section>;
}

function Row({ label, hint, children }: { label: string; hint?: ReactNode; children: (id: string) => ReactNode }) {
  const id = useId();
  return (
    <div className="field">
      <div><label htmlFor={id}>{label}</label>{hint && <p id={`${id}-hint`}>{hint}</p>}</div>
      <div className="control">{children(id)}</div>
    </div>
  );
}

function Toggle({ label, hint, on, set }: { label: string; hint?: ReactNode; on: boolean; set: (v: boolean) => void }) {
  return <Row label={label} hint={hint}>{(id) => <button id={id} role="switch" aria-checked={on} className="switch" onClick={() => set(!on)}><i /></button>}</Row>;
}

function Pick<T extends string | number>({ label, hint, value, options, set }: { label: string; hint?: ReactNode; value: T; options: readonly Choice<T>[]; set: (v: T) => void }) {
  return <Row label={label} hint={hint}>{(id) => <Menu id={id} value={value} set={set} choices={options} />}</Row>;
}

/** Commits on blur or Enter, so half-typed values are never saved. */
function TextField({ id, value, commit }: { id: string; value: string; commit: (v: string) => void }) {
  const [draft, setDraft] = useState(value);
  useEffect(() => setDraft(value), [value]);
  return <input id={id} value={draft} onChange={(e) => setDraft(e.target.value)} onBlur={() => draft !== value && commit(draft.trim())} onKeyDown={(e) => e.key === 'Enter' && e.currentTarget.blur()} />;
}

/** Keeps what is seldom needed out of sight, one click away. `now` says how it is set while it is closed. */
function Fold({ title, now, id, children }: { title: string; now?: ReactNode; id?: string; children: ReactNode }) {
  const [open, setOpen] = useState(false);
  const asked = useContext(Asked), body = useId();
  useEffect(() => { if (id && asked?.id === id) setOpen(true); }, [asked, id]);
  return (
    <div className="fold" id={id}>
      <button aria-expanded={open} aria-controls={body} onClick={() => setOpen(!open)}><strong>{title}</strong><span className="now">{now}</span><Icon name="chevron" size={16} /></button>
      <div id={body} className="folded" inert={!open}><div>{children}</div></div>
    </div>
  );
}

// ---- Sections ----------------------------------------------------------------------------

const mb = (bytes: number): string => `${Math.round(bytes / 1e6)} MB`;

/** Something that is being fetched, or has to be. */
function Fetch({ title, text, part, error, children }: { title: string; text: ReactNode; part: number | null; error: string; children: ReactNode }) {
  return (
    <div className="field fetch">
      <div>
        <strong>{title}</strong>
        <p>{text}</p>
        {part !== null && <div className="bar" role="progressbar" aria-label="Download" aria-valuemin={0} aria-valuemax={100} aria-valuenow={Math.floor(part * 100)}><i style={{ transform: `scaleX(${part})` }} /></div>}
        {error && <p className="bad" role="alert">{error}</p>}
      </div>
      <div className="control">{children}</div>
    </div>
  );
}

const EFFORTS = [['low', 'Low'], ['medium', 'Medium'], ['high', 'High'], ['xhigh', 'Extra high'], ['max', 'Max']] as const;
const SHARED = 'What you ask, the files you give it, and pictures of your screen during a task go to Anthropic.';

function Model({ claude, s, save }: { claude: ClaudeState } & Props) {
  const { status, plan, done, total, error, until, models, model } = claude;
  const efforts = EFFORTS.filter(([e]) => models.find((m) => m.id === model)?.efforts.includes(e));
  const best = models.some((m) => m.id === 'fable') ? 'Fable' : 'Opus';
  const loading = status === 'installing', signing = status === 'signing-in';
  return (
    <Section id="model" title="Claude">
      {status === 'unsupported' ? <p className="lead">There is no Claude for this kind of computer.</p>
        : status === 'checking' ? <p className="lead">One moment.</p>
        : status === 'ready' ? (
          <>
            <p className="lead">{until > Date.now() ? `Your limit is used up until ${clock(until)}. ${APP_NAME} can still open things until then.` : SHARED}</p>
            <Pick label="Model" hint={`${best === 'Opus' ? 'Opus is the smartest and the quickest to act.' : 'Fable is the smartest, Opus the quickest to act.'} Haiku uses the least of your limit.`} value={model} set={(id) => void save({ claude: { model: id } })} options={models.map((m) => [m.id, m.name, m.older ? 'Older' : undefined] as const)} />
            {efforts.length > 0 && <Pick label="Effort" hint="More helps with tricky tasks, but takes longer." value={s.claude.effort} set={(effort) => void save({ claude: { effort } })} options={efforts} />}
            <Fold title="Account" now={plan ? `${plan[0]!.toUpperCase()}${plan.slice(1)} plan` : 'Connected'}>
              <div className="field">
                <div><strong>Connected</strong><p>Counts towards your Claude limit, never costs extra. No chats are saved.</p></div>
                <div className="control"><button className="quiet" onClick={() => send('claude:disconnect')}>Disconnect</button></div>
              </div>
            </Fold>
          </>
        ) : (
          <Fetch
            title={signing ? 'Sign in with your browser' : loading ? `Getting Claude, ${mb(done)} of ${mb(total)}` : 'Connect your Claude plan'}
            text={signing ? 'Finish on the page from Anthropic that just opened, then come back here.' : `It does the thinking for ${APP_NAME}. ${SHARED}${status === 'absent' ? ` Fetches Claude Code once, ${mb(total)}.` : ''}`}
            part={loading ? done / total : null} error={loading || signing ? '' : error}
          >
            {loading || signing
              ? <button className="quiet" onClick={() => send('claude:cancel')}>Cancel</button>
              : <button className="primary" onClick={() => send('claude:connect')}>{status === 'absent' ? 'Connect' : 'Sign in'}</button>}
          </Fetch>
        )}
    </Section>
  );
}

function Teach({ s, save }: Props) {
  const [when, setWhen] = useState('');
  const [then, setThen] = useState('');
  const first = useRef<HTMLInputElement>(null), second = useRef<HTMLInputElement>(null);
  const add = (): void => {
    if (!then.trim()) {
      shake(second.current);
      return second.current?.focus();
    }
    void save({ lessons: learn(s.lessons, { when: when.trim(), then: then.trim() }) });
    setWhen('');
    setThen('');
    first.current?.focus();
  };
  return (
    <Section id="teach" title="Teach">
      <p className="lead">You can also just say it: “When I say homework, open Google Classroom.” Leave the first field empty for something it should always do.</p>
      {s.lessons.map((l, i) => (
        <div className="field lesson" key={`${l.when}|${l.then}`}>
          <div><strong>{l.when ? `“${l.when}”` : 'Always'}</strong><p>{l.then}</p></div>
          <div className="control"><button className="quiet" aria-label={`Forget ${l.when || l.then}`} onClick={() => void save({ lessons: s.lessons.filter((_, n) => n !== i) })}>Forget</button></div>
        </div>
      ))}
      <form className="teach" onSubmit={(e) => { e.preventDefault(); add(); }}>
        <div><label htmlFor="when">When I say</label><input id="when" ref={first} maxLength={120} value={when} placeholder="homework" onChange={(e) => setWhen(e.target.value)} /></div>
        <div><label htmlFor="then">Do this</label><input id="then" ref={second} maxLength={500} value={then} placeholder="open Google Classroom" onChange={(e) => setThen(e.target.value)} /></div>
        <button className="primary">Teach</button>
      </form>
      <Memory s={s} save={save} />
      <Timed />
    </Section>
  );
}

/** Reminders and what it will do by itself at a certain time. */
function Timed() {
  const [list, setList] = useState<Planned[]>([]);
  useEffect(() => {
    const load = (): void => void bridge.call('timers:list').then(setList);
    load();
    window.addEventListener('focus', load); // one may have come or gone while the window was open
    return () => window.removeEventListener('focus', load);
  }, []);
  return (
    <Fold id="timers" title="Reminders and timed tasks" now={list.length || 'None'}>
      <p className="lead">Just say it: “Remind me at 5 to call Mom”, “Set a timer for 10 minutes”, or “Open my homework every weekday at 4”. The computer has to be on. A timed task asks you before it sends, buys or deletes anything.</p>
      {list.map((t) => (
        <div className="field lesson" key={t.id}>
          <div><strong>{t.what[0]!.toUpperCase() + t.what.slice(1)}</strong><p>{t.when[0]!.toUpperCase() + t.when.slice(1)}</p></div>
          <div className="control"><button className="quiet" aria-label={`Remove ${t.what}`} onClick={() => void bridge.call('timers:remove', t.id).then(setList)}>Remove</button></div>
        </div>
      ))}
    </Fold>
  );
}

/** Tasks it does without asking Claude for every step. */
function Memory({ s, save }: Props) {
  const [list, setList] = useState<Known[]>([]);
  useEffect(() => {
    const load = (): void => void bridge.call('memory:list').then(setList);
    load();
    window.addEventListener('focus', load); // one may have been added while the window was open
    return () => window.removeEventListener('focus', load);
  }, []);
  const forget = (ask?: string): void => void bridge.call('memory:forget', ask).then(setList);
  return (
    <>
      <Toggle label="Remember tasks that worked" hint="It does them again right away, and asks Claude only when something on the screen is different. Kept on this computer." on={s.remember} set={(remember) => void save({ remember })} />
      {list.length > 0 && (
        <Fold id="memory" title="Remembered tasks" now={list.length}>
          {list.map((r) => (
            <div className="field lesson" key={r.ask}>
              <div><strong>{r.ask[0]!.toUpperCase() + r.ask.slice(1)}</strong><p>{r.steps.join(', ')}</p></div>
              <div className="control"><button className="quiet" aria-label={`Forget ${r.ask}`} onClick={() => forget(r.ask)}>Forget</button></div>
            </div>
          ))}
          {list.length > 1 && <div className="field"><div><strong>All of them</strong></div><div className="control"><button className="quiet" onClick={() => forget()}>Forget all</button></div></div>}
        </Fold>
      )}
    </>
  );
}

const LANGUAGES = [
  ['', 'Find out by itself'], ['ar', 'Arabic'], ['zh', 'Chinese'], ['nl', 'Dutch'], ['en', 'English'], ['fr', 'French'], ['de', 'German'], ['el', 'Greek'],
  ['it', 'Italian'], ['ja', 'Japanese'], ['ko', 'Korean'], ['pl', 'Polish'], ['pt', 'Portuguese'], ['es', 'Spanish'], ['vi', 'Vietnamese'],
] as const;

/** Takes a single key, by pressing it. */
function HeldKey({ id, value, set }: { id: string; value: string; set: (v: string) => void }) {
  const [recording, setRecording] = useState(false);
  const button = useRef<HTMLButtonElement>(null);
  const name = talkKeyName(talkKey(value, mac), mac);
  return (
    <button
      id={id} ref={button} className="quiet" aria-label={`Hold to talk: ${name}. Press to change`}
      onClick={() => setRecording(true)} onBlur={() => setRecording(false)}
      onKeyDown={(e) => {
        if (!recording) return;
        e.preventDefault();
        if (e.key === 'Escape') return setRecording(false);
        if (!TALK_KEY.test(e.code) || (e.code === 'AltRight' && !mac)) return shake(button.current);
        set(e.code);
        setRecording(false);
      }}
    >
      {recording ? 'Press a key' : name}
    </button>
  );
}

/** The one of the `steps` that comes closest, for values that were set by hand. */
const near = <T extends number>(value: number, steps: readonly T[]): T => steps.reduce((a, b) => (Math.abs(b - value) < Math.abs(a - value) ? b : a));

/** Getting what writes down speech. Nothing to see once it is there. */
function Speech({ local: { status, done, total, error } }: { local: LocalState }) {
  if (status === 'ready') return null;
  if (status === 'unsupported') return <p className="lead">Voice does not work on this kind of computer.</p>;
  const loading = status === 'downloading';
  return (
    <Fetch
      title={loading ? `${mb(done)} of ${mb(total)}` : done ? `Paused at ${mb(done)} of ${mb(total)}` : `Download voice, ${mb(total)}`}
      text={loading || done ? 'You can close this window meanwhile.' : 'Writes down what you say on this computer, so recordings never leave it. A natural voice for the answers follows, 270 MB. Free: Cohere Transcribe and Kokoro from huggingface.co, llama.cpp from github.com.'}
      part={loading || done ? done / total : null} error={loading ? '' : error}
    >
      {loading ? <button className="quiet" onClick={() => send('local:pause')}>Pause</button> : <button className="primary" onClick={() => send('local:install')}>{done ? 'Continue' : 'Download'}</button>}
      {!loading && done > 0 && <button className="quiet" onClick={() => send('local:remove')}>Discard</button>}
    </Fetch>
  );
}

/** What the row about the natural voice has to say while it is not here yet. */
const comes = ({ status, done, total, error }: SpeakerState): string =>
  status === 'ready' ? 'Made on this computer. It reads English, everything else is read by the voice of the system.'
    : error || (status === 'downloading' || done ? `${mb(done)} of ${mb(total)} are here. Until then the voice of the system speaks.` : `Comes by itself, ${mb(total)}, once voice is set up. Until then the voice of the system speaks.`);

function Voice({ s, save, local, speaker }: Props & { local: LocalState; speaker: SpeakerState }) {
  const [mics, setMics] = useState<{ id: string; name: string }[]>([]);
  useEffect(() => {
    void bridge.call('voice:inputs').then(async (all) => setMics(all ?? (await navigator.mediaDevices.enumerateDevices())
      .filter((x) => x.kind === 'audioinput' && x.deviceId && !['default', 'communications'].includes(x.deviceId)).map((x) => ({ id: x.deviceId, name: x.label }))));
  }, []);
  const v = s.voice;
  const set = (voice: Partial<Settings['voice']>): void => void save({ voice });
  return (
    <Section id="voice" title="Voice">
      <Speech local={local} />
      <Row label="Hold to talk" hint={`In any app. It can be ${mac ? 'right Option, right Ctrl' : 'right Ctrl'}, F1 to F24, Insert, Pause or Scroll Lock.`}>{(id) => <HeldKey id={id} value={v.key} set={(key) => set({ key })} />}</Row>
      <Toggle label={`Come when I say “Hey ${APP_NAME}, wake up”`} hint={`Only while it is in the ${mac ? 'menu bar' : 'system tray'}. The microphone stays open there to listen for it, and nothing leaves this computer.`} on={v.wake} set={(wake) => set({ wake })} />
      <Pick label="Speak aloud" value={v.speak} set={(speak) => set({ speak })} options={[['off', 'Never'], ['answers', 'Answers and questions'], ['everything', 'Everything it says']]} />
      {v.speak !== 'off' && (
        <Pick<string> label="Voice" hint={v.who === 'system' ? undefined : comes(speaker)} value={v.who} options={[...VOICES, ['system', mac ? 'The one of this Mac' : windows ? 'The one of Windows' : 'The one of the system']]}
          set={(who) => void save({ voice: { who } }).then(() => { if (speaker.status === 'ready' || who === 'system') send('voice:sample'); })} />
      )}
      <Fold title="More">
        <Pick label="Microphone" value={v.microphone} set={(microphone) => set({ microphone })} options={[['', 'System default'], ...mics.map((m, i) => [m.id, m.name || `Microphone ${i + 1}`] as const)]} />
        <Pick<string> label="Language" hint="Choosing yours avoids mix-ups in short sentences." value={v.language} set={(language) => set({ language })} options={LANGUAGES} />
        <Toggle label="Reduce background noise" hint="Try without it if words go missing." on={v.noise} set={(noise) => set({ noise })} />
        <Toggle label="Captions while I speak" on={v.liveCaptions} set={(liveCaptions) => set({ liveCaptions })} />
        <Pick label="Speaking speed" value={near(v.rate, [0.8, 1.05, 1.3, 1.6])} set={(rate) => set({ rate })} options={[[0.8, 'Slow'], [1.05, 'Normal'], [1.3, 'Fast'], [1.6, 'Very fast']]} />
        {local.hears && (
          <div className="field">
            <div><strong>Download for voice</strong><p>{mb(local.total + speaker.done)}. It writes down what you say{speaker.done > 0 && ' and reads the answers'}, on this computer.</p></div>
            <div className="control"><button className="quiet" onClick={() => send('local:remove')}>Remove</button></div>
          </div>
        )}
      </Fold>
    </Section>
  );
}

function Control({ s, save }: Props) {
  const [displays, setDisplays] = useState<DisplayInfo[]>([]);
  useEffect(() => void bridge.call('displays:list').then(setDisplays), []);
  const see = (capture: Partial<Settings['capture']>): void => void save({ capture });
  const asks = Object.entries(s.approvals) as [keyof Settings['approvals'], 'ask' | 'allow'][];
  const on = asks.filter(([, v]) => v === 'ask').length;
  return (
    <Section id="control" title="Control">
      <Pick label="Cursor speed" value={s.control.cursorSpeed} set={(cursorSpeed) => void save({ control: { cursorSpeed } })}
        options={[['slow', 'Slow, easy to follow'], ['natural', 'Natural'], ['fast', 'Fast'], ['instant', 'Instant']]} />
      <Pick label="When I click or type elsewhere" value={s.control.afterTakeover} set={(afterTakeover) => void save({ control: { afterTakeover } })}
        options={[['wait', 'Wait until I hand back'], ['resume', 'Carry on after 5 seconds']]} />
      <Fold title="Ask me before" now={on === asks.length ? 'Anything risky' : `${on + 2} of ${asks.length + 2}`}>
        {asks.map(([c, v]) => <Toggle key={c} label={CATEGORY_LABEL[c]} on={v === 'ask'} set={(ask) => void save({ approvals: { [c]: ask ? 'ask' : 'allow' } })} />)}
        <Row label="Payments, passwords and card details">{() => <span className="fixed">Always asks</span>}</Row>
      </Fold>
      <Fold title="More">
        <Pick label="Screen" value={s.capture.display} set={(display) => see({ display })}
          options={[['auto', 'Follow the active window'], ...displays.map((d) => [d.id, `${d.label}${d.primary ? ' (main)' : ''}`] as const)]} />
        <Pick label="Typing speed" value={near(s.control.typingDelayMs, [0, 6, 25, 60])} set={(typingDelayMs) => void save({ control: { typingDelayMs } })} options={[[60, 'Slow, easy to follow'], [25, 'Natural'], [6, 'Fast'], [0, 'Instant']]} />
        <Pick label="Check in with me" hint="It asks whether to keep going." value={near(s.maxSteps, [20, 40, 80, 160, 500])} set={(maxSteps) => void save({ maxSteps })} options={[[20, 'After 20 steps'], [40, 'After 40 steps'], [80, 'After 80 steps'], [160, 'After 160 steps'], [500, 'After 500 steps']]} />
        <Pick label="Checks per second" hint="How soon it notices that the screen has changed." value={near(s.capture.rate, [4, 8, 15, 30])} set={(rate) => see({ rate })} options={[[4, '4'], [8, '8'], [15, '15'], [30, '30']]} />
        <Toggle label="Read button and field names" hint="Makes clicks more precise and the approvals safer." on={s.capture.readControls} set={(readControls) => see({ readControls })} />
      </Fold>
    </Section>
  );
}

function Privacy({ s, save }: Props) {
  const p = s.privacy;
  const set = (privacy: Partial<Settings['privacy']>): void => void save({ privacy });
  return (
    <Section id="privacy" title="Privacy">
      <Row label="Black out these apps" hint="In every picture of your screen. Separate names with commas.">
        {(id) => <TextField id={id} value={p.hiddenApps.join(', ')} commit={(v) => set({ hiddenApps: v.split(',').map((x) => x.trim()).filter(Boolean) })} />}
      </Row>
      <Pick label="Keep a history on this computer" value={p.history} set={(history) => set({ history })} options={[['off', 'Off'], ['1d', '1 day'], ['7d', '7 days'], ['30d', '30 days']]} />
      {p.history !== 'off' && <Toggle label="Include screenshots" on={p.keepScreenshots} set={(keepScreenshots) => set({ keepScreenshots })} />}
      <Permissions />
      <Fold title="More">
        <div className="field"><div><strong>History folder</strong><p>Also notes why Claude could not answer, without anything you said.</p></div><div className="control"><button className="quiet" onClick={() => send('history:open')}>Open</button><button className="quiet" onClick={() => send('history:clear')}>Delete all</button></div></div>
        <Toggle label={`Show ${APP_NAME} in recordings`} hint="Screen recorders and calls see it then, and so does Claude." on={p.visibleInRecordings} set={(visibleInRecordings) => set({ visibleInRecordings })} />
      </Fold>
    </Section>
  );
}

const STATUS = { granted: 'Allowed', denied: 'Not allowed', unknown: 'Not checked', 'not-needed': 'Not needed here' } as const;

function usePermissions(): [PermissionInfo[], (list: PermissionInfo[]) => void] {
  const [list, setList] = useState<PermissionInfo[]>([]);
  useEffect(() => {
    const load = (): void => void bridge.call('permissions:list').then(setList);
    load();
    window.addEventListener('focus', load); // picks up changes made in system settings
    // System Settings stays in front on a Mac while one goes through the list.
    const often = mac ? setInterval(load, 2000) : undefined;
    return () => { window.removeEventListener('focus', load); clearInterval(often); };
  }, []);
  return [list, setList];
}

const Allowed = ({ list, set }: { list: PermissionInfo[]; set: (list: PermissionInfo[]) => void }): ReactNode => list.map((p) => (
  <div className="field" key={p.id}>
    <div><strong>{p.title}</strong><p>{p.why}</p></div>
    <div className="control">
      <span className={`fixed ${p.status === 'granted' ? 'good' : p.status === 'denied' ? 'bad' : ''}`}>{STATUS[p.status]}</span>
      {(p.ask || ((p.status === 'denied' || p.status === 'unknown') && (mac || windows))) && <button className="quiet" onClick={() => void bridge.call('permissions:request', p.id).then(set)}>{p.ask ?? (mac ? 'Allow' : 'Open system settings')}</button>}
    </div>
  </div>
));

function Permissions() {
  const [list, setList] = usePermissions();
  return (
    <Fold id="permissions" title="Permissions" now={!list.length ? '' : list.some((p) => p.status === 'denied') ? <span className="bad">Something is missing</span> : 'All fine'}>
      <Allowed list={list} set={setList} />
      {windows && <p className="lead">{APP_NAME} cannot control windows that run as administrator. Windows does not allow it.</p>}
    </Fold>
  );
}

function Shortcut({ value, set }: { value: string; set: (v: string) => void }) {
  const [recording, setRecording] = useState(false);
  const show = value.replace('CommandOrControl', mac ? '⌘' : 'Ctrl').replace('Control', 'Ctrl').split('+').join(' + ');
  return (
    <button
      className="quiet" aria-label={`Shortcut: ${show}. Press to change`}
      onClick={() => setRecording(true)} onBlur={() => setRecording(false)}
      onKeyDown={(e) => {
        if (!recording) return;
        e.preventDefault();
        if (e.key === 'Escape') return setRecording(false);
        if (['Control', 'Shift', 'Alt', 'Meta'].includes(e.key)) return;
        const mods = [(e.ctrlKey || e.metaKey) && (mac && e.ctrlKey && !e.metaKey ? 'Control' : 'CommandOrControl'), e.altKey && 'Alt', e.shiftKey && 'Shift'].filter(Boolean);
        if (!mods.length) return;
        const key = e.code === 'Space' ? 'Space' : e.code.startsWith('Key') ? e.code.slice(3) : e.code.startsWith('Digit') ? e.code.slice(5) : e.key;
        set([...mods, key].join('+'));
        setRecording(false);
      }}
    >
      {recording ? 'Press the new keys' : show}
    </button>
  );
}

/** The installer offers the same ones: scripts/setup/window.xaml. */
const INKS = [
  ['#8b3dff', 'Purple'], ['#5b5bff', 'Indigo'], ['#0a7cff', 'Blue'], ['#00b8d9', 'Cyan'], ['#00b86b', 'Green'], ['#ffc400', 'Yellow'],
  ['#ff4f00', 'Orange'], ['#f5222d', 'Red'], ['#ff5ca8', 'Pink'], ['#e5006d', 'Magenta'],
] as const;

const hueToHex = (h: number): string => `#${[0, 8, 4].map((n) => {
  const k = (n + h / 30) % 12;
  return Math.round((0.55 - 0.43 * Math.max(-1, Math.min(k - 3, 9 - k, 1))) * 255).toString(16).padStart(2, '0');
}).join('')}`;
const hexToHue = (hex: string): number => {
  const [r, g, b] = [1, 3, 5].map((i) => parseInt(hex.slice(i, i + 2), 16)) as [number, number, number];
  const max = Math.max(r, g, b), d = max - Math.min(r, g, b) || 1;
  return Math.round((max === r ? (g - b) / d + 6 : max === g ? (b - r) / d + 2 : (r - g) / d + 4) * 60) % 360;
};

/** Ten to choose from, and a slider for every other. */
function Colour({ label, value, shown = value, set, open, children }: { label: string; value: string; shown?: string; set: (hex: string) => void; open?: boolean; children?: ReactNode }) {
  const [hue, setHue] = useState<number | null>(null);
  useEffect(() => setHue(null), [value]);
  const commit = (): void => { if (hue !== null) set(hueToHex(hue)); };
  const seen = hue === null ? shown : hueToHex(hue);
  const all = (
    <>
      <div className="inks" role="radiogroup" aria-label={label}>
        {children}
        {INKS.map(([hex, name]) => <button key={hex} role="radio" aria-checked={value === hex} aria-label={name} title={name} style={{ background: hex }} onClick={() => set(hex)} />)}
      </div>
      <input
        type="range" className="hue" min={0} max={359} aria-label={`${label}: any other`} value={hue ?? hexToHue(shown)} style={{ '--thumb': seen } as React.CSSProperties}
        onChange={(e) => setHue(Number(e.target.value))} onPointerUp={commit} onKeyUp={commit} onBlur={commit}
      />
    </>
  );
  return open ? all : <Fold title={label} now={<i className="dot" style={{ background: seen }} />}>{all}</Fold>;
}

/** New versions of the app. The button is there for when it does not happen by itself. */
function Updates({ u: { status, version, next, done, total, error, checked, byHand }, s, save }: { u: UpdateState } & Props) {
  if (status === 'off') return <Row label={`${APP_NAME} ${version}`}>{() => <span className="fixed">This copy does not update itself</span>}</Row>;
  const loading = status === 'loading', here = status === 'found' || status === 'ready';
  const by = byHand ? (mac ? 'macOS asks for its permissions once more afterwards. ' : 'The system asks for your password. ') : s.autoUpdate && !error && status === 'ready' ? 'It installs itself once you are not using it. ' : '';
  return (
    <div id="updates">
      <Fetch
        title={loading ? `Getting ${APP_NAME} ${next}, ${mb(done)} of ${mb(total)}` : status === 'installing' ? `Updating to ${next}` : here ? `${APP_NAME} ${next} is here` : `${APP_NAME} ${version}`}
        text={loading ? 'You can close this window meanwhile.' : status === 'installing' ? `${APP_NAME} closes for a few seconds and comes back.` : here ? `${by}You have ${version}. Your settings stay as they are.` : status === 'checking' ? 'Looking for a new version.' : checked ? `Up to date. Last checked ${clock(checked)}.` : 'Not checked yet.'}
        part={loading ? done / total : null} error={error}
      >
        {here ? <button className="primary" onClick={() => send('update:install')}>Update now</button>
          : status === 'idle' && <button className="quiet" onClick={() => send('update:check')}>Check for updates</button>}
      </Fetch>
      {!byHand && <Toggle label="Update automatically" hint="Gets new versions and installs them while you are not using it." on={s.autoUpdate} set={(autoUpdate) => void save({ autoUpdate })} />}
    </div>
  );
}

/** Windows has an uninstaller with a window of its own. Elsewhere it is asked here. */
function Uninstall() {
  const [sure, setSure] = useState(false);
  if (windows) return <div className="field"><div><strong>Uninstall {APP_NAME}</strong><p>Asks you once more first, and whether your settings should go, too.</p></div><div className="control"><button className="quiet" onClick={() => send('app:uninstall')}>Uninstall</button></div></div>;
  return (
    <div className="field remove" key={String(sure)}>
      <div>
        <strong>{sure ? `Take ${APP_NAME} off this computer?` : `Uninstall ${APP_NAME}`}</strong>
        <p>{sure ? 'It closes, and what it downloaded goes with it. Your settings can stay for later.' : 'Asks you once more first.'}</p>
      </div>
      <div className="control">
        {sure ? (
          <>
            <button className="quiet" onClick={() => setSure(false)}>Cancel</button>
            <button className="quiet" onClick={() => send('app:uninstall', false)}>Keep settings</button>
            <button className="primary" onClick={() => send('app:uninstall', true)}>Remove all</button>
          </>
        ) : <button className="quiet" onClick={() => setSure(true)}>Uninstall</button>}
      </div>
    </div>
  );
}

function AppSection({ s, save, update, installed }: Props & { update: UpdateState; installed: boolean }) {
  return (
    <Section id="app" title="App">
      <Updates u={update} s={s} save={save} />
      <Row label="Shortcut" hint="Opens the panel, or stops a running task.">{() => <Shortcut value={s.shortcut} set={(shortcut) => void save({ shortcut })} />}</Row>
      <Toggle label={windows ? 'Start with Windows' : 'Start when I log in'} on={s.startup} set={(startup) => void save({ startup })} />
      <Pick label="Appearance" value={s.theme} set={(theme) => void save({ theme })} options={[['system', 'Match the system'], ['light', 'Light'], ['dark', 'Dark']]} />
      <Pick label="Animations" value={s.motion} set={(motion) => void save({ motion })} options={[['on', 'On'], ['system', 'Match the system'], ['off', 'Off']]} />
      <Colour label="Accent colour" value={s.ink} set={(ink) => void save({ ink })} />
      <Colour label="Cursor colour" value={s.cursorInk} shown={s.cursorInk || s.ink} set={(cursorInk) => void save({ cursorInk })}>
        <button className="same" role="radio" aria-checked={!s.cursorInk} onClick={() => void save({ cursorInk: '' })}>Like the accent</button>
      </Colour>
      <div className="field"><div><strong>Quit {APP_NAME}</strong><p>The cross on the panel only puts it in the {mac ? 'menu bar' : 'system tray'}.</p></div><div className="control"><button className="quiet" onClick={() => send('app:quit')}>Quit</button></div></div>
      {installed && <Uninstall />}
    </Section>
  );
}

// ---- First steps -------------------------------------------------------------------------------

/** Its cursor, in the colour that is chosen. */
const Pointer = (): ReactNode => (
  <svg className="pointer" viewBox="0 0 512 512" aria-hidden="true">
    <clipPath id="fold"><path d="M90.500 44.200L452.500 178.200A36 36 0 0 1 455.600 244.400L313 313L244.400 455.600A36 36 0 0 1 178.200 452.500L44.200 90.500A36 36 0 0 1 90.500 44.200Z" /></clipPath>
    <g clipPath="url(#fold)"><path className="lit" d="M0 0L512 512H0Z" /><path className="dim" d="M0 0L512 512V0Z" /><path className="edge" d="M0 0L512 512" /></g>
  </svg>
);

/** Where no installer asks for it: one thing at a time, and everything can wait. */
function Welcome({ s, save, claude, local }: Props & { claude: ClaudeState; local: LocalState }) {
  const [list, setList] = usePermissions();
  const [at, setAt] = useState(0);
  const missing = list.some((p) => p.status === 'denied' || p.status === 'unknown');
  // Once it has something to allow, the step stays, so that nothing jumps when it is done.
  const asks = useRef(mac);
  asks.current ||= missing;
  const steps = [
    { id: 'colour', title: 'Pick your colour', text: 'For the panel and the cursor. Both can be changed later.', done: true,
      body: <Colour open label="Accent colour" value={s.ink} set={(ink) => void save({ ink })} /> },
    { id: 'key', title: 'Hold a key to talk', text: 'While you hold it, Glyphs listens. Click the key to choose another one.', done: true,
      body: <HeldKey id="held" value={s.voice.key} set={(key) => void save({ voice: { key } })} /> },
    ...(asks.current ? [{ id: 'allow', title: 'Let it see and click', text: mac ? 'macOS asks for each of these once. After screen recording it may want to open Glyphs again.' : 'Your desktop shows its own question for each of these.', done: !missing,
      body: <Allowed list={list} set={setList} /> }] : []),
    { id: 'claude', title: 'Connect Claude', text: 'Glyphs works with your own Claude plan.', done: claude.status === 'ready', body: <Model claude={claude} s={s} save={save} /> },
    { id: 'voice', title: 'Give it ears', text: 'Only needed for talking. Typing works without it.', done: local.status === 'ready' || local.status === 'downloading',
      body: local.status === 'ready' ? <p className="lead good">Voice is ready.</p> : <Speech local={local} /> },
  ];
  const n = Math.min(at, steps.length - 1), step = steps[n]!, last = n === steps.length - 1;
  return (
    <div className="welcome">
      <header />
      <main>
        <Pointer />
        <div className="step" key={step.id} data-step={step.id}>
          <h1>{step.title}</h1>
          {step.text && <p className="lead">{step.text}</p>}
          {step.body}
        </div>
      </main>
      <footer>
        <ol aria-label={`Step ${n + 1} of ${steps.length}`}>{steps.map((x, i) => <li key={x.id} aria-current={i === n ? 'step' : undefined} />)}</ol>
        {n > 0 && <button className="quiet" onClick={() => setAt(n - 1)}>Back</button>}
        <button className={step.done ? 'primary' : 'quiet'} onClick={() => (last ? send('app:welcomed') : setAt(n + 1))}>{last ? `Start ${APP_NAME}` : step.done ? 'Next' : 'Later'}</button>
      </footer>
    </div>
  );
}

// ---- Page ------------------------------------------------------------------------------------

function App() {
  const [s, save] = useSettings();
  const state = useAppState();
  const [current, setCurrent] = useState<string>('model');
  const [asked, setAsked] = useState<{ id: string } | null>(null);
  const page = useRef<HTMLElement>(null);
  /** The place that was asked for. It holds its place until the user scrolls, clicks or types. */
  const target = useRef<string | null>(null);

  const go = (id: string, behavior: ScrollBehavior = 'smooth'): void => {
    target.current = id;
    setAsked({ id });
    const place = document.getElementById(id);
    setCurrent(place?.closest('section')?.id ?? id);
    place?.scrollIntoView({ block: 'start', behavior });
  };
  useEffect(() => bridge.on('section', go), []);
  const ready = Boolean(s && state);
  useEffect(() => { if (state) document.body.classList.toggle('opaque', !state.glass); }, [state?.glass]);
  // A freshly opened window gets its section in the address, because it cannot hear messages yet.
  useEffect(() => { if (ready && location.hash) go(location.hash.slice(1), 'instant'); }, [ready]);
  // Microphones and permissions arrive late and push the page around.
  useEffect(() => {
    const el = page.current;
    if (!el) return;
    const sizes = new ResizeObserver(() => {
      if (target.current) document.getElementById(target.current)?.scrollIntoView({ block: 'start', behavior: 'instant' });
    });
    for (const section of el.children) sizes.observe(section);
    const release = (): void => { target.current = null; };
    const events = ['wheel', 'pointerdown', 'keydown'] as const;
    for (const e of events) el.addEventListener(e, release, { passive: true });
    return () => {
      sizes.disconnect();
      for (const e of events) el.removeEventListener(e, release);
    };
  }, [ready]);

  if (!s || !state) return null;
  if (location.hash === '#welcome') return <Welcome s={s} save={save} claude={state.claude} local={state.local} />;
  const onScroll = (): void => {
    if (target.current) return;
    const el = page.current!;
    const atEnd = el.scrollTop + el.clientHeight >= el.scrollHeight - 4;
    const seen = atEnd ? SECTIONS.at(-1) : SECTIONS.findLast(([id]) => (document.getElementById(id)?.getBoundingClientRect().top ?? 1e9) < 150);
    if (seen) setCurrent(seen[0]);
  };

  return (
    <Asked value={asked}>
      <header>
        <nav aria-label="Sections">
          {SECTIONS.map(([id, title]) => <button key={id} aria-current={current === id ? 'true' : undefined} onClick={() => go(id)}>{title}{id === 'app' && updateWaits(state.update, s.autoUpdate) && <i className="news" title="There is an update" />}</button>)}
        </nav>
      </header>
      <main ref={page} onScroll={onScroll}>
        <Model claude={state.claude} s={s} save={save} />
        <Teach s={s} save={save} />
        <Voice s={s} save={save} local={state.local} speaker={state.speaker} />
        <Control s={s} save={save} />
        <Privacy s={s} save={save} />
        <AppSection s={s} save={save} update={state.update} installed={state.installed} />
      </main>
    </Asked>
  );
}

createRoot(document.getElementById('root')!).render(<App />);
