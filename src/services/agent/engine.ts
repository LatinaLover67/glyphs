import type { Given } from '../../shared/files.ts';
import type { Settings, Category, Lesson } from '../../shared/settings.ts';
import { ALWAYS_ASK } from '../../shared/settings.ts';
import { canThink, clock, type AppState, type ChatMessage, type Phase, type Shape } from '../../shared/state.ts';
import type { Point, WindowInfo } from '../input/driver.ts';
import { formatCombo, MODIFIERS, parseSequence, type Modifier } from '../input/keys.ts';
import type { Claude } from '../claude/claude.ts';
import { FRAME, type Reply } from '../claude/talk.ts';
import { ModelError } from '../local/errors.ts';
import type { UiElement } from '../ui-tree/types.ts';
import { called, namesOf, sameName } from './called.ts';
import { Conversation, type ToolCall, type Turn } from './conversation.ts';
import { describe } from './describe.ts';
import { apply, readLesson, sayLesson } from './lessons.ts';
import { readQuick, type Quick } from './quick.ts';
import type { AppsPort, DesktopOp, InputPort, JournalPort, Observation, Opening, OverlayPort, Perception, SpeechPort, SystemDo, SystemPort, TimersPort } from './ports.ts';
import { askOf, count, fits, hit, lookedRight, lookOf, match, rulesOf, sceneAt, sceneOf, speaksForItself, Trace, type Routine, type RoutinesPort, type Scene, type Step, type Touched } from './routines.ts';
import { askBack, deedOf, Past, readUndo, stays, type Back, type Deed, type Done } from './undo.ts';
import { isBrowser, shows, siteIn } from '../apps/places.ts';
import { addressIn, findSearchBar, isSearchBar, landed } from '../apps/searchbar.ts';
import { isHiddenApp } from '../capture/hidden.ts';
import { assess, FILES, followSelection, wipes, type RiskInput, type Verdict } from './risk.ts';
import { parseCall, type ParsedCall } from './tools.ts';

export interface EngineDeps {
  settings: () => Settings;
  state: () => AppState;
  update: (patch: Partial<AppState>) => void;
  /** Does all the thinking. */
  claude: Pick<Claude, 'next' | 'rest' | 'settled'>;
  /** Keeps what the user taught. */
  teach?: (lesson: Lesson) => void;
  /** What worked before, to be done again without thinking. */
  routines?: RoutinesPort;
  /** Hears about every request that failed, including those a second try made up for. */
  trouble?: (err: ModelError) => void;
  perception: Perception;
  input: InputPort;
  apps: AppsPort;
  /** Volume, dark mode and the like, without a mouse. */
  system?: SystemPort | null;
  timers?: TimersPort | null;
  overlay: OverlayPort;
  speech: SpeechPort;
  /** Makes sure that the user sees a question, also when an app fills the screen. Gives back what makes the screen as it was. */
  reveal?: () => Promise<() => Promise<void>>;
  journal: JournalPort;
  platform?: NodeJS.Platform;
  sleep?: (ms: number, signal?: AbortSignal) => Promise<void>;
}

/** Thrown to unwind the current turn. The loop decides what happens next. */
class Interrupted extends Error {
  constructor() {
    super('interrupted');
  }
}

interface Outcome {
  text: string;
  /** The screen may have changed, so take a new picture before thinking again. */
  look: boolean;
  /** Skip the rest of this batch: what it assumed is no longer true. */
  halt?: boolean;
}

interface Request {
  text: string;
  files: Given[];
  /** Its time has come. Nobody asked for it just now. */
  timed?: boolean;
}

/** What the model hears when the user gives something and says nothing. */
const WORDLESS = 'What is this? Say it in a sentence or two.';

/** "No, that is wrong" right after something was done from memory. */
const WRONG = /^(?:no\b|nope\b|wrong\b|not (?:that|what|right|like)\b|that(?:['’]?s| is| was) (?:wrong|not)\b|you did (?:it|the) wrong)/i;
const UNKNOWN: RoutinesPort = { find: () => null, keep: () => {}, worked: () => {}, drop: () => {}, stiffen: () => {} };

const defaultSleep = (ms: number, signal?: AbortSignal): Promise<void> =>
  new Promise((resolve, reject) => {
    if (signal?.aborted) return reject(new Interrupted());
    const t = setTimeout(done, ms);
    function done(): void {
      signal?.removeEventListener('abort', cancel);
      resolve();
    }
    function cancel(): void {
      clearTimeout(t);
      reject(new Interrupted());
    }
    signal?.addEventListener('abort', cancel, { once: true });
  });

const NOT_THERE = 'Refused: undo in a file manager also reaches what the user did elsewhere. Take your steps back by hand: give files their old names and move them back.';

/** Three things pictures seldom show. Without a word about them the model does the same thing again and again. */
const AT_END = 'That worked: the text cursor is at the end now, even if the picture does not show it. Go on with the next part.';
const SAVED = 'Saved, unless a window now asks for a name or shows an error. Do not save again or check it.';
const OWN_BAR = ({ what, site }: { what: string; site: string }): string => `look for “${what}” on ${site} with the search bar of the site itself`;
const PASTED = 'Pasted. A file manager may take a second to show it. It worked unless a window asks something, so do not refresh or paste again.';
const CLOSED = 'That is closed now, unless it asks about something. Do not open it again to check.';

/** Their name says what they do, whatever they look like. A file or a field with the same name can be another one. */
const SAYS = new Set(['button', 'splitbutton', 'checkbox', 'radio', 'switch', 'tab']);
/** So long a control may take to come up that is clicked by its name. */
const CALLED_MS = 4000;
/** A window that has shown no control at all by then is not going to. */
const NAMELESS_MS = 1200;
/** So many pictures one answer may ask for on the way. */
const LOOKS = 8;
/** A screen that never rests is a video or a game, and waiting for it is no use. */
const RESTLESS_MS = 900;

interface Batch { ran: { call: ToolCall; text: string }[]; look: boolean; halted: boolean; changed: boolean }

let nextId = 0;
const uid = (): string => `m${Date.now().toString(36)}${(nextId++).toString(36)}`;

/**
 * Observe, think, act, repeat; interruptible at every await.
 *
 * One AbortController covers "the current turn" (model request plus actions).
 * A new message, a pause or a takeover aborts it, and the loop starts the next
 * turn from a fresh screenshot with the conversation intact.
 */
export class AgentEngine {
  private readonly d: Required<EngineDeps>;
  private readonly conversation = new Conversation();
  private readonly inbox: Request[] = [];
  private turn = new AbortController();
  private running: Promise<void> | null = null;
  private stopping = false;
  private blocked: 'paused' | 'user' | null = null;
  private held = false;
  private wake: (() => void) | null = null;
  private observation: Observation | null = null;
  private screenWanted: number | undefined;
  /** Claude itself wants to look, and not because something was done. */
  private behind = false;
  private actedSinceLook = false;
  /** What Claude has seen last, with what was on the screen then. */
  private pictured: Observation | null = null;
  /** When that was. */
  private lookedAt = 0;
  /** Claude wants a picture at this point of its moves. It is taken before the next one, or is the one that comes anyway. */
  private glance = false;
  /** The pictures on the way since then. */
  private glances: string[] = [];
  /** When the last action began. */
  private actedAt = 0;
  /** A window or page was just opened, and takes longer to be complete than a menu. */
  private opening = false;
  /** What came of the moves of the current reply so far. */
  private batch: Batch = { ran: [], look: false, halted: false, changed: true };
  private driftSkips = 0;
  /** A click of the current reply was made. */
  private clicked = false;
  /** What the last steps did, to notice when the agent goes in circles. */
  private trail: string[] = [];
  /** Everything is selected, by the agent's own doing. What it types next takes the place of it all. */
  private selected = false;
  private toldToAdd = false;
  /** What it typed last, and in which window. */
  private typed = { text: '', window: '' };
  private toldTwice = false;
  private resumeTimer: NodeJS.Timeout | null = null;
  private pendingApproval: { id: string; resolve: (yes: boolean) => void } | null = null;
  private pendingQuestion: { id: string; resolve: (answer: string) => void } | null = null;
  /** What the user taught that matters for this task. */
  private taught: string[] = [];
  /** Writes down what is done, for the next time. Null when this is not worth it, or somebody stepped in. */
  private trace: Trace | null = null;
  /** What it will do from memory, as soon as it has the screen. */
  private recall: Routine | null = null;
  /** The last request that was done from memory. */
  private recalled: Routine | null = null;
  /** Doing a step from memory right now. */
  private byHeart = false;
  /** What this task has changed so far, and what the ones before it did. */
  private deeds: Deed[] = [];
  private readonly past = new Past();
  /** What this task is about, for when it is taken back. */
  private asked = '';
  /** Taking this back right now. */
  private undoing: Done | null = null;
  /** The kind of consequence the step has that was just let through. */
  private weight: Category | null = null;
  /** The user may not be there, so nothing with consequences happens without an OK. */
  private timed = false;
  /** What the last step was done to, and where. Null when it did nothing. */
  private touch: Touched | null = null;
  private touchedAt: Point | null = null;
  /** The control that was clicked last. */
  private clickedOn: UiElement | null = null;

  constructor(deps: EngineDeps) {
    this.d = { reveal: async () => async () => {}, platform: process.platform, sleep: defaultSleep, teach: () => {}, routines: UNKNOWN, system: null, timers: null, trouble: () => {}, ...deps };
  }

  get isRunning(): boolean {
    return this.running !== null;
  }

  // ---- What the user can do at any time ----------------------------------

  /** Something the user set for this time. The same as a request, but it asks before everything that has consequences. */
  begin(task: string): void {
    this.send(task, [], true);
  }

  send(raw: string, files: Given[] = [], timed = false): void {
    const text = raw.trim();
    if (!text && !files.length) return;
    this.d.speech.hush();
    if (!timed) this.say('user', text, undefined, files);
    if (!timed && !files.length && !this.pendingQuestion && this.note(text)) return;

    if (this.pendingQuestion) {
      // An answer is only words. What came with it is told right after it.
      if (files.length) this.inbox.push({ text: 'This belongs to my answer.', files });
      return this.answer(this.pendingQuestion.id, text || 'See what I just gave you.', false);
    }
    this.inbox.push({ text, files, timed });
    if (!this.running) {
      this.running = this.run().finally(() => {
        this.running = null;
        // A message that landed while the last run was winding down starts a new one.
        if (this.inbox.length && !this.stopping) this.running = this.run().finally(() => { this.running = null; });
      });
      return;
    }
    // Talking to a waiting agent hands control back to it.
    this.blocked = null;
    this.interrupt();
  }

  /** Reminders and the like are only written down, which disturbs nothing that is going on. */
  private note(text: string): boolean {
    const { lessons } = this.d.settings();
    // What the user taught comes first.
    if (!this.d.timers || readLesson(text)?.when || apply(text, lessons).text !== text) return false;
    const heard = this.d.timers.hear(text);
    if (!heard) return false;
    this.d.journal.write({ kind: 'task', text });
    this.d.journal.write({ kind: 'answer', text: heard.said });
    this.say('agent', heard.said, heard.id ? 'timers' : undefined);
    this.d.speech.say(heard.said, 'answer');
    if (this.running) return true;
    this.conversation.add({ role: 'user', text });
    this.conversation.add({ role: 'assistant', text: heard.said, calls: [] });
    if (heard.id) this.past.add(text, [{ text: heard.said, back: { timer: heard.id } }]);
    return true;
  }

  stop(reason = 'Stopped.'): void {
    this.inbox.length = 0;
    this.d.speech.hush();
    this.d.input.disarm();
    if (!this.running) return;
    this.stopping = true;
    this.blocked = null;
    this.d.journal.write({ kind: 'stop', text: reason });
    this.interrupt();
  }

  pause(): void {
    if (!this.running || this.stopping) return;
    this.blocked = 'paused';
    this.d.input.disarm();
    this.d.speech.hush();
    this.interrupt();
  }

  resume(): void {
    if (!this.blocked) return;
    this.blocked = null;
    this.release();
  }

  /** The user clicked or typed somewhere else. Input is already locked by the host. */
  userTookOver(): void {
    if (!this.running || this.stopping || this.blocked) return;
    this.blocked = 'user';
    // The host has already locked itself; repeat it in case an unlock was on its way.
    this.d.input.disarm();
    this.d.speech.hush();
    this.interrupt();
  }

  /** While the user is speaking, finish the current action but do not begin another. */
  hold(on: boolean): void {
    this.held = on;
    if (!on) this.release();
  }

  approve(id: string, yes: boolean): void {
    if (this.pendingApproval?.id === id) this.pendingApproval.resolve(yes);
  }

  answer(id: string, text: string, echo = true): void {
    if (this.pendingQuestion?.id !== id) return;
    if (echo) this.say('user', text);
    this.pendingQuestion.resolve(text);
  }

  async newConversation(): Promise<void> {
    this.stop();
    await this.running;
    this.conversation.clear();
    this.past.clear();
    this.d.overlay.send({ t: 'clear' });
    this.d.update({ messages: [], plan: [], task: null });
  }

  // ---- The loop ------------------------------------------------------------

  private async run(): Promise<void> {
    this.stopping = false;
    this.blocked = null;
    this.observation = this.pictured = null;
    this.glances = [];
    this.trail = [];
    this.toldToAdd = false;
    this.typed = { text: '', window: '' };
    this.toldTwice = false;
    this.taught = [];
    this.trace = this.recall = null;
    this.deeds = [];
    this.asked = '';
    this.undoing = null;
    this.timed = false;
    /** Watching the screen and holding the mouse. What needs neither is done before that. */
    let started = false;
    let look = true;
    let empty = 0;
    let stumbles = 0;
    let note = '';
    let stepLimit = this.d.settings().maxSteps;
    this.d.update({ task: { steps: 0, startedAt: Date.now() }, plan: [] });
    this.phase('thinking', 'Thinking');

    try {
      this.d.overlay.send({ t: 'clear' });
      while (!this.stopping) {
        this.turn = new AbortController();
        try {
          const waited = await this.gate(started);
          if (waited) {
            look = true;
            this.trace = this.recall = null;
            note = waited === 'user' ? 'The user took over for a while and has handed control back. Check what changed.' : 'The task was paused and has resumed.';
          }
          let left = started || !this.inbox.length;
          for (const request of this.inbox.splice(0)) {
            left = (await this.take(request, !started)) || left;
            look = true;
          }
          if (!left) break;

          if (!started) {
            await this.d.claude.settled();
            this.check();
            if (!canThink(this.d.state())) throw new ModelError(this.d.state().claude.status === 'ready' ? 'limit' : 'signed-out');
            this.phase('thinking', 'Looking at your screen');
            await Promise.all([this.d.perception.start(), this.d.input.arm()]);
            started = true;
            if (this.opening) await this.settle();
          }
          if (this.recall) {
            const { did, done, stuck } = await this.replay(this.recall);
            if (done && !this.inbox.length) {
              this.answered('Done.', this.undoable());
              await this.remember('Done.');
              break;
            }
            if (stuck) note = `[From memory, this came next, and it did not go through: ${stuck}]`;
            if (did.length) note = `${note} [These steps are done already, the way they worked last time: ${did.join('; ')}. Do not do them again. See in the picture whether the task is finished, and go on from there if it is not.]`.trim();
          }
          if (look) {
            this.phase('thinking', this.d.state().status || 'Looking at your screen');
            await this.look(note);
            look = false;
            note = '';
          }
          const task = this.d.state().task!;
          if (task.steps >= stepLimit) {
            await this.confirmContinue(`That is ${task.steps} steps so far. Keep going?`);
            stepLimit += this.d.settings().maxSteps;
          }

          const reply = await this.think();
          if (!reply) {
            // It broke off after the first moves. They count, so it goes on from a new picture.
            if (++stumbles > 2) throw new ModelError('stopped');
            look = true;
            continue;
          }
          this.d.update({ task: { ...this.d.state().task!, steps: task.steps + 1 } });

          if (!reply.calls.length) {
            if (!reply.text) {
              if (++empty > 2) throw new ModelError('bad-output');
              this.conversation.add({ role: 'user', text: '[Your reply was empty. Continue with a tool call, or say in words that you are finished.]' });
              continue;
            }
            this.conversation.add({ role: 'assistant', text: reply.text, calls: [] });
            if (this.inbox.length) continue;
            // It is on the screen already, so only what it did not say is added.
            this.close(reply.text);
            this.d.speech.say(reply.text + this.stays(), 'answer');
            this.d.journal.write({ kind: 'answer', text: reply.text });
            await this.remember(reply.text);
            break;
          }

          empty = 0;
          this.conversation.add({ role: 'assistant', text: reply.text, calls: reply.calls, did: reply.next });
          this.d.speech.say(reply.next, 'narration');
          look = await this.act(reply.calls, Boolean(reply.done));
          if (reply.done && this.wentWell(reply.calls) && !this.inbox.length) {
            this.conversation.add({ role: 'assistant', text: reply.done, calls: [] });
            this.say('agent', reply.done + this.stays(), this.undoable());
            this.d.speech.say(reply.done + this.stays(), 'answer');
            this.d.journal.write({ kind: 'answer', text: reply.done });
            await this.remember(reply.done);
            break;
          }
          const times = this.repeats(reply.calls);
          if (times >= 6) {
            await this.confirmContinue('I have tried the same thing six times and it gets me no further. Keep going?');
            this.trail = [];
          } else if (times >= 3) note = `You have now done exactly this ${times} times and the task is not finished. Try a different way.`;
        } catch (err) {
          const cut = err instanceof Interrupted || (err instanceof ModelError && err.kind === 'aborted') || this.turn.signal.aborted;
          if (!cut) throw err;
          this.conversation.closeOpenCalls('Not run: the user stepped in.');
          this.trace = this.recall = null;
          look = true;
        }
      }
      if (this.stopping) {
        this.conversation.closeOpenCalls('Not run: the user stopped the task.');
        this.conversation.add({ role: 'user', text: '[I stopped the task here.]' });
        this.say('notice', 'Stopped');
        this.unlearn();
      }
    } catch (err) {
      this.conversation.closeOpenCalls('Not run: an error ended the task.');
      this.fail(err);
    } finally {
      if (this.resumeTimer) clearTimeout(this.resumeTimer);
      if (!this.undoing) this.past.add(this.asked, this.deeds);
      this.d.input.sleep();
      this.d.perception.stop();
      this.d.claude.rest();
      this.d.overlay.send({ t: 'mode', mode: 'off' });
      this.d.overlay.send({ t: 'target', rect: null });
      this.held = false;
      this.blocked = null;
      this.d.update({ phase: 'idle', status: '', approval: null, question: null });
    }
  }

  /**
   * What can be done with a message right away: remember a lesson, or open what
   * it names. Returns whether anything is left for the model. Only the `first`
   * message of a task is handled this way, the others belong to what is going on.
   */
  private async take({ text, files, timed }: Request, first: boolean): Promise<boolean> {
    if (first) this.timed = timed === true;
    this.d.journal.write({ kind: 'task', text: [text, ...files.map((f) => `(${f.name})`)].filter(Boolean).join(' ') });
    const { lessons } = this.d.settings();
    const lesson = files.length ? null : readLesson(text);
    if (lesson) {
      this.d.teach(lesson);
      if (first) {
        this.conversation.add({ role: 'user', text });
        return this.answered(sayLesson(lesson), 'memory');
      }
      this.say('agent', sayLesson(lesson), 'memory');
      if (lesson.when) return true;
    }
    const { text: meant, taught } = apply(text, lessons);
    this.taught = [...new Set([...taught, ...this.taught])];
    const turn: Turn = { role: 'user', text: meant || WORDLESS, ...(files.length && { files }) };
    this.conversation.add(turn);
    if (WRONG.test(text.trim())) this.unlearn();
    if (first) this.recalled = null;
    else this.trace = this.recall = null;
    if (first) this.asked = meant;
    if (!first || !text) return true;

    const back = files.length ? null : readUndo(meant), done = back && this.past.take(back);
    if (done) return this.takeBack(done, turn);
    if (back === 'task') return this.answered('There is nothing of mine to undo. I only know what I did since this conversation began.');

    const front = await this.d.perception.frontWindow();
    const quick = files.length ? null : readQuick(meant, front, this.d.platform);
    this.check();
    if (quick && (!quick.system || this.d.system)) return this.quickly(quick);

    const ask = files.length || !this.d.settings().remember ? null : askOf(meant);
    if (ask) {
      this.trace = new Trace(ask, this.taught);
      this.recall = this.d.routines.find(ask, rulesOf(this.taught), meant);
    }
    const here = front && isBrowser(front.app) ? siteIn(front.title) : null;
    const plan = await this.d.apps.plan(meant, here);
    this.check();
    const opened: string[] = [], sought: string[] = [], left: string[] = [];
    for (const thing of plan?.things ?? []) {
      const { seek } = thing, there = Boolean(seek && !seek.anew && here === seek.site);
      if (there) {
        if (await this.seek(seek!, front)) sought.push(`“${seek!.what}” on ${seek!.site}`);
        else left.push(OWN_BAR(seek!));
        continue;
      }
      const action = `Open ${thing.name}`;
      const refused = await this.guard([assess({ kind: 'open', name: thing.name, app: '', title: '' })], action);
      if (refused) return this.answered(`I did not open ${thing.name}.`);
      this.phase('acting', action);
      this.actedAt = Date.now();
      const r = await thing.open();
      this.log('action', action, r.ok ? 'done' : r.message);
      this.check();
      // The model may find another way.
      if (!r.ok) return true;
      opened.push(r.name);
      this.deeds.push({ text: `Opened ${r.name}` });
      this.opening = true;
      if (!seek) continue;
      if (await this.seek(seek, null)) sought.push(`“${seek.what}” on ${seek.site}`);
      else left.push(OWN_BAR(seek));
    }
    if (sought.length || left.length) {
      const rest = [...left, plan!.rest].filter(Boolean).join(', then ');
      if (!rest && !files.length) return this.answered(`Looked up ${sought.join(' and ')}.`);
      const news = [opened.length && `${opened.join(', ')} just opened for this.`, sought.length && `The results for ${sought.join(' and ')} are on the screen.`].filter(Boolean).join(' ');
      turn.text = `${rest || meant}${news && `\n(${news})`}`;
      return true;
    }
    if (!opened.length) return true;
    const names = opened.length > 1 ? `${opened.slice(0, -1).join(', ')} and ${opened.at(-1)}` : opened[0]!;
    if (!plan!.rest && !files.length) return this.answered(`Opened ${names}.`);
    turn.text = `${plan!.rest || meant}\n(${names} ${opened.length > 1 ? 'were' : 'was'} just opened for this.)`;
    return true;
  }

  /**
   * Looks something up on a website the way a person does: a click on its own
   * search bar, the words, Enter. False when that is not certain to have worked,
   * and then Claude has a look. `on` is the window when the page is there already.
   */
  private async seek({ what, site }: NonNullable<Opening['seek']>, on: WindowInfo | null): Promise<boolean> {
    if (!this.d.settings().capture.readControls) return false;
    const why = `Look for “${what}” on ${site}`, end = Date.now() + (on ? 5000 : 9000);
    this.phase('acting', why);
    await this.d.input.arm();
    let pressed = false, seen = '', since = 0;
    while (Date.now() < end) {
      const front = await this.d.perception.frontWindow();
      this.check();
      if (front && isBrowser(front.app) && (on ? front.id === on.id : shows(front.title, site))) {
        const { elements } = await this.d.perception.controls(this.turn.signal), bar = findSearchBar(elements.values(), pressed);
        this.check();
        const place = bar ? `${bar.on.role} ${bar.at.x} ${bar.at.y}` : '';
        if (place !== seen) [seen, since] = [place, Date.now()];
        // A page that is still loading shows its search bar before it can use it, and the button beside it even sooner.
        if (bar && Date.now() - since >= (bar.button ? 700 : on ? 0 : 400)) {
          const refused = await this.guard([assess({ kind: 'click', target: bar.on, app: front.app, title: front.title })], `Click ${bar.on.name}`, undefined, bar.on.bounds);
          if (refused || (await this.perform({ kind: 'click', at: bar.at, button: 'left', count: 1, modifiers: [] }, why, 'Clicked.')).halt) return false;
          pressed ||= bar.button;
          const done = await this.fillBar(what, why);
          if (done !== null) return done;
        }
      }
      await this.d.sleep(80, this.turn.signal);
    }
    return false;
  }

  /** Null when the click did not bring the keyboard into a field, so that it can be tried again. */
  private async fillBar(what: string, why: string): Promise<boolean | null> {
    const inBar = async (ok: (e: UiElement) => boolean, tries: number): Promise<UiElement | null> => {
      for (let i = 0; i < tries; i++) {
        const now = await this.d.perception.focusedControl();
        this.check();
        if (isSearchBar(now) && ok(now!)) return now;
        await this.d.sleep(50, this.turn.signal);
      }
      return null;
    };
    const holds = (e: UiElement): boolean => e.value === undefined || e.value.trim().toLowerCase() === what.toLowerCase();
    let bar = await inBar(() => true, 14);
    if (!bar) return null;
    for (let i = 0; ; i++) {
      // Words from the last time are replaced.
      if (bar.value?.trim() && (await this.keys({ keys: [this.d.platform === 'darwin' ? 'cmd+a' : 'ctrl+a'], why, effect: 'none' })).halt) return false;
      if ((await this.type({ text: what, submit: false, why, effect: 'none' })).halt) return false;
      if (await inBar(holds, 12)) break;
      // A page that has only just finished may have swallowed letters, or taken the keyboard away again. Once more, and then somebody has to look.
      if (i) return false;
      if (!(bar = await inBar(() => true, 6))) return null;
    }
    if ((await this.keys({ keys: ['enter'], why, effect: 'none' })).halt) return false;
    for (const end = Date.now() + 5000; Date.now() < end;) {
      const { front, elements } = await this.d.perception.controls(this.turn.signal);
      this.check();
      if (front && landed(what, front.title, addressIn(elements.values()))) return true;
      await this.d.sleep(80, this.turn.signal);
    }
    return false;
  }

  /** One of the small things that need neither a picture nor a model. The same rules apply as to everything else. */
  private async quickly(q: Quick): Promise<boolean> {
    if (q.system) return this.tellSystem(q.system);
    if (!q.keys && !q.type && !q.scroll) return this.answered(q.said);
    const front = await this.d.perception.frontWindow();
    if (q.fill && !q.idle && await this.isThere(q.fill)) return this.answered(`There is something called “${q.fill}” here already.`);
    this.check();
    await this.d.input.arm();
    const before = q.fill ? await this.d.perception.focusedControl() : null, began = Date.now();
    let r: Outcome;
    if (q.scroll) {
      const w = (await this.d.perception.frontWindow())?.bounds;
      this.check();
      if (!w) return this.answered('There is no window to scroll in.');
      r = await this.perform({ kind: 'scroll', at: { x: w.x + w.width / 2, y: w.y + w.height / 2 }, dx: 0, dy: q.scroll }, q.said, q.said);
    } else r = q.type ? await this.type({ text: q.type, submit: false, why: 'Type', effect: 'none' }) : await this.keys({ keys: q.keys!, why: '', effect: 'none' });
    if (q.fill && !r.halt) {
      // Without the field, somebody has to look.
      if (!(await this.fieldAfter(before))) return true;
      r = await this.type({ text: q.fill, submit: true, why: q.said, effect: 'none' });
    }
    if (!r.halt && !q.idle && !q.scroll) {
      const back: Back | null = !front ? null : q.back ? { keys: q.back, window: front.id } : q.fill && this.d.system ? { system: { do: 'unfolder-here', window: front.id, name: q.fill, since: began } } : null;
      this.deeds.push({ text: q.said, ...(back && { back }) });
    }
    return this.answered(r.halt ? 'That did not work. Say it once more, or in other words.' : q.said);
  }

  /** Whether a text field got the keyboard that did not have it before. */
  private async fieldAfter(before: UiElement | null): Promise<boolean> {
    const place = (e: UiElement | null): string => (e ? `${e.role} ${e.bounds.x} ${e.bounds.y}` : '');
    for (let i = 0; i < 25; i++) {
      const now = await this.d.perception.focusedControl();
      this.check();
      if (now?.role === 'textbox' && !now.secret && place(now) !== place(before)) return true;
      await this.d.sleep(60, this.turn.signal);
    }
    return false;
  }

  private async isThere(name: string): Promise<boolean> {
    const { elements } = await this.d.perception.controls(this.turn.signal);
    return [...elements.values()].some((e) => [e.name, e.value].some((v) => v?.trim().toLowerCase() === name.toLowerCase()));
  }

  private async tellSystem(what: SystemDo): Promise<false> {
    this.phase('acting', 'One moment');
    try {
      const { said, back } = await this.d.system!.do(what);
      this.log('action', said, 'done');
      if (back) this.deeds.push({ text: said, back: { system: back } });
      return this.answered(said);
    } catch (err) {
      return this.answered((err as Error).message);
    }
  }

  // ---- Taking it back ------------------------------------------------------------

  /** Does the exact opposite of every step where there is one. Otherwise Claude gets the list. */
  private async takeBack(done: Done, turn: Turn): Promise<boolean> {
    this.undoing = done;
    const steps = done.deeds.filter((d) => !d.gone).toReversed();
    if (!steps.length) return this.answered(stays(done.deeds).trim());
    const backs = steps.flatMap((d): Back[] => (d.back ? [d.back] : []));
    if (backs.length === steps.length) {
      const failed = await this.goBack(backs);
      if (failed === null) return this.answered(`Undone: ${done.ask}.${stays(done.deeds)}`);
      if (failed) return this.answered(failed);
    }
    turn.text = askBack(done);
    return true;
  }

  /** Null when all went well, a word for the user when it cannot be done, and empty when Claude should have a look. */
  private async goBack(backs: Back[]): Promise<string | null> {
    for (const [i, back] of backs.entries()) {
      this.phase('acting', 'Taking it back');
      if ('timer' in back) {
        this.d.timers?.drop(back.timer);
        continue;
      }
      if ('system' in back) {
        try {
          await this.d.system!.do(back.system);
        } catch (err) {
          return (err as Error).message;
        }
        continue;
      }
      await this.d.input.arm();
      if ((await this.d.perception.frontWindow())?.id !== back.window && !(await this.d.input.focusWindow(back.window))) return i ? 'I could only take back a part of it, because the window is gone.' : 'That window is gone, so there is nothing to take back.';
      this.check();
      if ((await this.keys({ keys: back.keys, why: 'Taking it back', effect: 'none' })).halt) return i ? 'I could only take back a part of it.' : '';
    }
    return null;
  }

  /** Whether the user gets a button to take it back. Opening something is no reason for one. */
  private undoable(): 'undo' | undefined {
    return !this.undoing && this.deeds.some((d) => !d.gone && !d.text.startsWith('Opened ')) ? 'undo' : undefined;
  }

  private stays(): string {
    return this.undoing ? stays(this.undoing.deeds) : '';
  }

  /** Completes the last thing it said. */
  private close(text: string): void {
    const { messages } = this.d.state(), last = messages.at(-1), more = this.stays(), fix = this.undoable();
    if (last?.text === text && (more || fix)) this.d.update({ messages: [...messages.slice(0, -1), { ...last, text: text + more, ...(fix && { fix }) }] });
  }

  /** Ends a task that took no model. */
  private answered(text: string, fix?: ChatMessage['fix']): false {
    this.conversation.add({ role: 'assistant', text, calls: [] });
    this.say('agent', text, fix);
    this.d.speech.say(text, 'answer');
    this.d.journal.write({ kind: 'answer', text });
    return false;
  }

  // ---- From memory -------------------------------------------------------------

  /** Does what worked last time, up to the first thing that is different now. `done` when nothing is left to look at. */
  private async replay(r: Routine): Promise<{ did: string[]; done: boolean; stuck?: string }> {
    this.recall = null;
    this.recalled = r;
    const did: string[] = [], sure = speaksForItself(r);
    let same = true;
    for (const [i, step] of r.steps.entries()) {
      this.phase('acting', step.why || 'Doing it like last time');
      const call = await this.again(step, i === 0);
      if (!call) return { did, done: false };
      this.byHeart = true;
      const outcome = await this.execute(call).finally(() => { this.byHeart = false; });
      this.check();
      if (outcome.halt) return { did, done: false, stuck: outcome.text };
      this.trace?.add(call, this.touch, Boolean(step.along));
      if (i === r.steps.length - 1) same = Boolean(r.varied) || lookOf(this.touch?.control ?? null) === r.proof?.before;
      did.push(outcome.text.replace(/\.$/, ''));
    }
    await this.settle();
    this.check();
    return { did, done: sure && same && lookedRight(r, await this.scene()) };
  }

  /** Waits a moment for what the step was done to. Null when it is not there, or not the way it was. */
  private async again(step: Step, first: boolean): Promise<ParsedCall | null> {
    const patient = this.opening;
    if (patient || !(first || step.along)) await this.settle();
    for (const end = Date.now() + (patient ? 4000 : 1200); ;) {
      this.check();
      const [o, focused] = step.do === 'open' ? [this.observation, null] : await Promise.all([this.d.perception.controls(this.turn.signal), this.d.perception.focusedControl()]);
      if (o) this.observation = o;
      // There is no picture yet that a click could be compared with. The control itself is.
      this.actedSinceLook = true;
      const found = step.do === 'open' ? { name: 'open_app', args: { name: step.name, why: step.why } } : match(step, o!, focused);
      if (found) {
        const call = parseCall(found.name, JSON.stringify(found.args));
        if (call.name !== 'click') return call;
        const live = hit(await this.d.perception.controlAt(this.where(call.args)));
        if (fits(step, live)) return call;
        // The right thing in another state will not change by waiting.
        if (live && step.do === 'click' && live.role === step.on.role && (live.state ?? '') !== step.on.state) return null;
      }
      if (Date.now() > end) return null;
      await this.d.sleep(60, this.turn.signal);
    }
  }

  /** The window as it is now, and how the last thing it touched looks. */
  private async scene(): Promise<Scene> {
    const at = this.touchedAt;
    const [now, control] = await Promise.all([this.d.perception.controls(this.turn.signal), at ? this.d.perception.controlAt(at).then(hit) : this.d.perception.focusedControl()]);
    return sceneAt(now, control);
  }

  /** The user did not want what was just done from memory. */
  private unlearn(): void {
    const r = this.recalled;
    this.recalled = null;
    if (r) this.d.routines[r.varied ? 'stiffen' : 'drop'](r.ask);
  }

  /** Notes what a step is about to be done to. */
  private touches(front: WindowInfo | null, control: UiElement | null, at: Point | null): void {
    const o = this.observation;
    // What stands in a private app is neither remembered nor told to Claude later.
    if (front && isHiddenApp(front, this.d.settings().privacy.hiddenApps)) [front, control] = [{ ...front, title: 'Private' }, null];
    this.touch = { front, control, among: count(o, control), ...(o && { scene: sceneOf(o, control) }) };
    this.touchedAt = at;
  }

  /** Keeps what was done, now that it worked. */
  private async remember(said: string): Promise<void> {
    const { trace } = this;
    if (!trace) return;
    try {
      if (trace.steps.length) {
        await this.d.perception.settle({ since: this.actedAt, quietMs: 100, maxMs: 600 }, this.turn.signal);
        trace.settled(await this.scene());
      }
      const r = trace.result(said), old = this.recalled;
      // The same steps under other names teach nothing new.
      if (r && old && old.ask !== r.ask && r.whole && r.steps.length === old.steps.length) this.d.routines.worked(old.ask);
      else if (r) this.d.routines.keep(r);
      else if (old && !old.varied) this.d.routines.drop(old.ask);
    } catch {
      // It takes a little longer next time, that is all.
    }
  }

  /** How often this step occurs among the last ten. Scrolling and waiting are meant to be repeated. */
  private repeats(calls: ToolCall[]): number {
    const step = calls.filter((c) => ['click', 'drag', 'type_text', 'press_keys', 'open_app', 'focus_window'].includes(c.name)).map((c) => {
      // The words change from one time to the next, and the place by a few pixels.
      const place = (v: number): number => (Math.abs(v) <= 1 ? Math.round(v * 60) : Math.round(v / 15));
      try {
        return c.name + JSON.stringify({ ...(JSON.parse(c.arguments || '{}') as object), why: '' }, (_, v) => (typeof v === 'number' ? place(v) : v));
      } catch {
        return c.name + c.arguments;
      }
    }).join();
    if (!step) return 0;
    this.trail = [...this.trail.slice(-9), step];
    return this.trail.filter((s) => s === step).length;
  }

  /** Waits out pauses, takeovers and speech. Reports what it waited for, if anything. */
  private async gate(arm = true): Promise<'paused' | 'user' | null> {
    let waited: 'paused' | 'user' | null = null;
    while (!this.stopping && (this.blocked || this.held)) {
      if (this.blocked) {
        waited = this.blocked;
        this.phase(this.blocked, this.blocked === 'user' ? 'You have control' : 'Paused');
        this.d.overlay.send({ t: 'mode', mode: 'off' });
        if (this.blocked === 'user' && this.d.settings().control.afterTakeover === 'resume') {
          this.resumeTimer = setTimeout(() => this.resume(), 5000);
        }
      }
      await new Promise<void>((r) => {
        this.wake = r;
      });
      if (this.resumeTimer) clearTimeout(this.resumeTimer);
    }
    if (this.stopping) throw new Interrupted();
    // Every turn starts here, including after an approval that was cut short while input was locked.
    if (arm) await this.d.input.arm();
    return waited;
  }

  private release(): void {
    this.wake?.();
    this.wake = null;
  }

  private interrupt(): void {
    this.turn.abort(new Interrupted());
    this.pendingApproval?.resolve(false);
    this.pendingQuestion?.resolve('');
    this.release();
  }

  private check(): void {
    if (this.stopping || this.turn.signal.aborted) throw new Interrupted();
  }

  // ---- Seeing ----------------------------------------------------------------

  private async look(note: string): Promise<void> {
    const screen = this.screenWanted, behind = this.behind;
    this.screenWanted = undefined;
    this.behind = this.glance = false;
    this.lookedAt = Date.now();
    this.pictured = this.observation = await this.d.perception.observe({ frame: FRAME, screen, behind }, this.turn.signal);
    this.check();
    this.actedSinceLook = false;
    const before = this.glances.splice(0);
    this.conversation.add({ role: 'observation', text: describe(this.observation, note, before.length), images: [...before, ...this.observation.images] });
  }

  /** A picture between two moves of the same answer. Claude gets all of them together at the end. */
  private async peek(): Promise<void> {
    this.glance = this.behind = false;
    if (this.glances.length >= LOOKS) return;
    await this.settle();
    const { images } = await this.d.perception.observe({ frame: FRAME, passing: true }, this.turn.signal);
    this.check();
    this.glances.push(...images);
    // Claude did not see this yet when it chose the next place to click.
    this.clicked = true;
  }

  // ---- Thinking --------------------------------------------------------------

  /** Asks Claude, and carries out each move as soon as it is known. Null when the answer broke off after some of them. */
  private async think(): Promise<Reply | null> {
    for (let attempt = 1; ; attempt++) {
      this.check();
      this.phase('thinking', this.d.state().status || 'Thinking');
      this.clicked = this.glance = false;
      const batch: Batch = (this.batch = { ran: [], look: false, halted: false, changed: true });
      let doing = Promise.resolve(), next = '', waits = false, broken: unknown = null;
      try {
        const reply = await this.d.claude.next({ turns: this.conversation.turns, taught: this.taught }, (what) => {
          next = what;
          this.phase('thinking', what);
        }, this.turn.signal, (move) => {
          doing = doing.then(async () => {
            // The whole answer decides about words that stand there already.
            waits ||= Boolean(this.typesAgain([move], true));
            if (!waits && !broken) await this.step(move);
          }).catch((err: unknown) => { broken ??= err; });
        });
        await doing;
        if (broken) throw broken;
        this.check();
        if (reply.text) this.say('agent', reply.text);
        return reply;
      } catch (err) {
        await doing;
        if (batch.ran.length) {
          this.conversation.add({ role: 'assistant', text: '', calls: batch.ran.map((r) => r.call), did: next });
          for (const { call, text } of batch.ran) this.result(call, text);
        }
        if (!(err instanceof ModelError) || err.kind === 'aborted') throw err;
        this.d.trouble(err);
        // Nobody else can go on with the task, so a hiccup is given a second chance.
        if (attempt > 1 || !['stopped', 'timeout', 'offline'].includes(err.kind)) throw err;
        if (batch.ran.length) return null;
        if (err.kind === 'offline') {
          this.phase('thinking', 'Connecting again');
          await this.d.sleep(2500, this.turn.signal);
        }
      }
    }
  }

  // ---- Acting ------------------------------------------------------------------

  /** Carries out what of a reply is not done yet, and waits for the screen to follow. Returns whether a new look is needed. */
  private async act(calls: ToolCall[], last = false): Promise<boolean> {
    const { batch } = this;
    for (const { call, text } of batch.ran) this.result(call, text);
    const rest = calls.slice(batch.ran.length);
    const twice = this.typesAgain(rest);
    if (twice) {
      batch.halted = true;
      rest.forEach((c, i) => this.result(c, i ? 'Not run: see above.' : twice));
      return true;
    }
    for (const call of rest) {
      await this.step(call);
      this.result(call, batch.ran.at(-1)!.text);
    }
    // After the last moves nobody looks again, so it only matters whether a click did anything.
    if (last && !this.opening && !batch.halted && !calls.some((c) => c.name === 'click' || c.name === 'drag')) return true;
    if (batch.look && this.actedSinceLook) batch.changed = await this.settle(last);
    return batch.look || batch.halted;
  }

  private async step(call: ToolCall): Promise<void> {
    const { batch } = this;
    const note = (text: string): void => void batch.ran.push({ call, text });
    if (batch.halted) return note('Not run: an earlier step in this batch did not go as expected.');
    this.check();
    if (this.held) await this.gate();
    let parsed: ParsedCall;
    try {
      parsed = parseCall(call.name, call.arguments);
    } catch (err) {
      batch.halted = true;
      return note(`Error: ${(err as Error).message}`);
    }
    await this.observation?.ready;
    if (this.glance) await this.peek();
    // What was just opened has to be there before anything is typed into it.
    if (this.opening && !['open_app', 'wait', 'set_plan'].includes(parsed.name)) await this.settle();
    const along = batch.ran.length > 0;
    const outcome = await this.execute(parsed);
    if (!outcome.halt) this.trace?.add(parsed, this.touch, along);
    note(outcome.text);
    batch.look ||= outcome.look;
    batch.halted = Boolean(outcome.halt);
    this.check();
  }

  private async settle(any = false): Promise<boolean> {
    const { opening } = this;
    this.opening = false;
    return this.d.perception.settle({ since: this.actedAt, quietMs: opening ? 300 : any ? 0 : 100, maxMs: opening ? 3000 : RESTLESS_MS }, this.turn.signal);
  }

  /** Whether the last moves can be believed without another picture. A click that changed nothing on the screen may have missed. */
  private wentWell(calls: ToolCall[]): boolean {
    return !this.batch.halted && (this.batch.changed || !calls.some((c) => c.name === 'click' || c.name === 'drag'));
  }

  /** The model sometimes does a whole step again, and the word would stand there twice. It is told once, then it may. */
  private typesAgain(calls: ToolCall[], onlyAsk = false): string {
    const { text, window } = this.typed;
    if (this.toldTwice || text.trim().length < 3 || window !== this.observation?.front?.id) return '';
    if (!calls.some((c) => c.name === 'type_text' && (JSON.parse(c.arguments) as { text?: unknown }).text === text)) return '';
    if (!onlyAsk) this.toldTwice = true;
    return `Not done: "${text.slice(0, 60)}" was typed here already. If the picture shows it, go on with the next part. If it belongs there twice, do this again.`;
  }

  private result(call: ToolCall, text: string): void {
    this.conversation.add({ role: 'tool', callId: call.id, name: call.name, text });
  }

  private pointFor(a: { element?: string; x?: number; y?: number }): Point | null {
    const o = this.observation;
    if (!o) return null;
    if (a.element) {
      const e = o.elements.get(a.element);
      return e ? { x: e.bounds.x + e.bounds.width / 2, y: e.bounds.y + e.bounds.height / 2 } : null;
    }
    if (a.x === undefined || a.y === undefined) return null;
    // From a position in the picture, 0 to 1000 each way, to the desktop. Null when it is not on the screen.
    const { view, screen: { bounds: b } } = o;
    const x = view.x + (a.x / 1000) * view.width, y = view.y + (a.y / 1000) * view.height;
    if (x < b.x || y < b.y || x > b.x + b.width || y > b.y + b.height) return null;
    // Stay a hair inside the edge: the far edge belongs to the next screen.
    return { x: Math.min(x, b.x + b.width - 1), y: Math.min(y, b.y + b.height - 1) };
  }

  private where(a: { element?: string; x?: number; y?: number }): Point {
    const p = this.pointFor(a);
    if (p) return p;
    if (a.element) throw new Error(`Control "${a.element}" is not in the latest list. Use an id from the newest screenshot, or coordinates.`);
    if (a.x === undefined || a.y === undefined) throw new Error('Give either an element id or both x and y.');
    throw new Error(`Point ${a.x},${a.y} is outside the screen.`);
  }

  /** Smallest listed control that contains the point. */
  private listedAt(p: Point, o = this.observation): UiElement | null {
    let best: UiElement | null = null;
    for (const e of o?.elements.values() ?? []) {
      const b = e.bounds;
      if (p.x < b.x || p.y < b.y || p.x > b.x + b.width || p.y > b.y + b.height) continue;
      if (!best || b.width * b.height < best.bounds.width * best.bounds.height) best = e;
    }
    return best;
  }

  private async execute(call: ParsedCall): Promise<Outcome> {
    this.weight = null;
    const outcome = await this.carry(call);
    const deed = outcome.halt ? null : deedOf(call, this.touch, this.weight);
    if (deed) this.deeds.push(deed);
    return outcome;
  }

  private async carry(call: ParsedCall): Promise<Outcome> {
    this.touch = null;
    try {
      switch (call.name) {
        case 'click': return await (call.args.called ? this.clickCalled(call.args.called, call.args) : this.click(call.args));
        case 'move': {
          const at = this.where(call.args);
          return await this.perform({ kind: 'move', at }, call.args.why || 'Hover', 'Moved the pointer.');
        }
        case 'drag': return await this.drag(call.args);
        case 'scroll': {
          const { direction, amount, why } = call.args;
          const hasTarget = call.args.element !== undefined || call.args.x !== undefined;
          const at = hasTarget ? this.where(call.args) : this.centre();
          const sign = direction === 'up' || direction === 'left' ? -1 : 1;
          const vertical = direction === 'up' || direction === 'down';
          return await this.perform(
            { kind: 'scroll', at, dx: vertical ? 0 : sign * amount, dy: vertical ? sign * amount : 0 },
            why || `Scroll ${direction}`, `Scrolled ${direction} ${amount}.`,
          );
        }
        case 'type_text': return await this.type(call.args);
        case 'press_keys': return await this.keys(call.args);
        case 'open_app': return await this.open(call.args);
        case 'focus_window': {
          const w = this.observation?.windows.get(call.args.window);
          if (!w) return { text: `Error: no window "${call.args.window}" in the latest list.`, look: true, halt: true };
          this.phase('acting', call.args.why || `Switch to ${w.name}`);
          this.actedAt = Date.now();
          const ok = await this.d.input.focusWindow(w.id);
          this.actedSinceLook = true;
          this.selected = false;
          this.log('action', `Switched to ${w.name}`, ok ? 'done' : 'failed');
          return { text: ok ? 'Window is in front.' : 'The system did not allow switching to that window.', look: true, halt: !ok };
        }
        case 'look':
          this.screenWanted = call.args.screen;
          this.behind = this.glance = true;
          return { text: 'A new image follows.', look: true };
        case 'wait':
          this.phase('acting', call.args.why || 'Waiting');
          await this.waitFor(call.args.seconds);
          return { text: 'Waited.', look: true };
        case 'draw': return this.draw(call.args);
        case 'set_plan':
          this.d.update({ plan: call.args.steps });
          return { text: 'Shown to the user.', look: false };
        case 'ask_user': {
          const answer = await this.ask(call.args.question, call.args.options);
          return { text: `The user answered: ${answer}`, look: true };
        }
      }
    } catch (err) {
      if (err instanceof Interrupted || this.turn.signal.aborted) throw new Interrupted();
      return { text: `Error: ${(err as Error).message}`, look: true, halt: true };
    }
  }

  /** A wait is over once something large has changed on the screen and is at rest. A very long one is meant for a download and the like. */
  private async waitFor(seconds: number): Promise<void> {
    if (seconds > 10) return this.d.sleep(seconds * 1000, this.turn.signal);
    // A page is blank for a moment before it is there, and a button that lights up is not yet what it does. Looking too early costs a whole answer.
    const quietMs = seconds > 1 ? 600 : 150, since = this.actedSinceLook ? this.actedAt : this.lookedAt;
    for (const end = Date.now() + seconds * 1000; Date.now() < end;) {
      if (await this.d.perception.settle({ since, quietMs, maxMs: end - Date.now(), big: seconds > 1 }, this.turn.signal)) return;
      await this.d.sleep(30, this.turn.signal);
    }
  }

  private centre(): Point {
    const w = this.observation?.front?.bounds ?? this.observation!.screen.bounds;
    return { x: w.x + w.width / 2, y: w.y + w.height / 2 };
  }

  /**
   * A one-line field that has the cursor. In a window that asks for a file name the old name is selected, ready
   * to be replaced. A click would undo that, and the new name would end up behind the old one.
   */
  private async hasCursor(target: UiElement | null): Promise<boolean> {
    if (target?.role !== 'textbox' || target.bounds.height > 60) return false;
    const f = await this.d.perception.focusedControl();
    this.check();
    return f?.role === 'textbox' && Math.abs(f.bounds.x - target.bounds.x) < 2 && Math.abs(f.bounds.y - target.bounds.y) < 2 && Math.abs(f.bounds.width - target.bounds.width) < 2;
  }

  /** The next key of a keypad: the control is there as before, and just like the one that was clicked last. Such a click changes nothing about the others. */
  private async onSamePad(at: Point): Promise<boolean> {
    const last = this.clickedOn, { pictured } = this, listed = this.listedAt(at, pictured);
    if (!last || !listed?.name || listed.role !== 'button' || last.role !== 'button') return false;
    const [live, front] = await Promise.all([this.d.perception.controlAt(at).then(hit), this.d.perception.frontWindow()]);
    this.check();
    const near = (x: number, y: number): boolean => Math.abs(x - y) <= 2;
    const same = (p: UiElement, q: UiElement): boolean => near(p.bounds.width, q.bounds.width) && near(p.bounds.height, q.bounds.height);
    return front?.id === pictured?.front?.id && live?.name === listed.name && live.role === listed.role && same(live, last) &&
      near(live.bounds.x, listed.bounds.x) && near(live.bounds.y, listed.bounds.y);
  }

  /** Whether the control that Claude saw there is still the same one. It may look different by now, such as a button that can be pressed at last. */
  private async stillThere(at: Point): Promise<boolean> {
    const { pictured } = this, listed = this.listedAt(at, pictured);
    if (!listed?.name || !SAYS.has(listed.role)) return false;
    const [live, front] = await Promise.all([this.d.perception.controlAt(at).then(hit), this.d.perception.frontWindow()]);
    this.check();
    const near = (x: number, y: number): boolean => Math.abs(x - y) <= 2, p = listed.bounds, q = live?.bounds;
    return front?.id === pictured?.front?.id && live?.name === listed.name && live.role === listed.role && live.enabled && (live.state ?? '') === (listed.state ?? '') && (live.value ?? '') === (listed.value ?? '') &&
      near(p.x, q!.x) && near(p.y, q!.y) && near(p.width, q!.width) && near(p.height, q!.height);
  }

  /** Clicks what has this name as soon as it is there, stands still and is not covered. So Claude can plan past what it has not seen yet. */
  private async clickCalled(name: string, a: Extract<ParsedCall, { name: 'click' }>['args']): Promise<Outcome> {
    const place = (e?: UiElement): string => (e ? Object.values(e.bounds).map(Math.round).join() : '');
    const before = this.observation ? called(this.observation.elements, name) : [];
    let seen = before.length === 1 ? place(before[0]![1]) : '', last = new Map<string, UiElement>();
    this.phase('acting', a.why || `Click ${name}`);
    for (let waited = 0, end = Date.now() + CALLED_MS; waited < CALLED_MS && Date.now() < end; waited += 40) {
      const now = await this.d.perception.controls(this.turn.signal);
      this.check();
      last = now.elements;
      const found = called(now.elements, name);
      if (found.length > 1) return { text: `Not clicked: there are ${found.length} things called "${name}" here. Give the position of the right one.`, look: true, halt: true };
      const [id, e] = found[0] ?? [];
      if (e && place(e) === seen) {
        const live = hit(await this.d.perception.controlAt({ x: e.bounds.x + e.bounds.width / 2, y: e.bounds.y + e.bounds.height / 2 }));
        this.check();
        if (!live || sameName(live.name, name)) {
          // The positions Claude gives still belong to its picture.
          const { elements, front, windows } = now;
          this.observation = this.observation ? { ...this.observation, elements, front, windows, ready: undefined } : now;
          this.actedSinceLook = this.clicked = true;
          return this.click({ ...a, called: undefined, element: id });
        }
      }
      seen = place(e);
      if (!last.size && waited > NAMELESS_MS) break;
      await this.d.sleep(40, this.turn.signal);
    }
    const names = namesOf(last);
    return { text: `Not clicked: nothing called "${name}" can be clicked here.${names.length ? ` These can: ${names.join(', ')}.` : ' No names are known in this window, so give positions.'}`, look: true, halt: true };
  }

  private async click(a: Extract<ParsedCall, { name: 'click' }>['args']): Promise<Outcome> {
    const at = this.where(a);
    if (!a.element) {
      // The first click may change everything, such as close the window. The next one is only good if its place still looks the same.
      if (this.clicked && !(await this.onSamePad(at))) {
        await this.d.perception.settle({ since: this.actedAt, quietMs: 60, maxMs: 600 }, this.turn.signal);
        this.check();
        if ((await this.d.perception.drift(at)) > 0.2 && !(await this.stillThere(at))) return { text: 'Not clicked yet: look at the new screenshot first.', look: true, halt: true };
      }
      this.clicked = true;
    }
    const modifiers = a.modifiers.map((m) => parseSequence(m)[0]!.key).filter((m): m is Modifier => (MODIFIERS as readonly string[]).includes(m));

    // The picture may be stale by the time the model answers. Never click on something it did not see.
    if (!this.actedSinceLook && this.driftSkips < 2 && (await this.d.perception.drift(at)) > 0.4) {
      this.driftSkips++;
      return { text: 'Not clicked: the screen changed at that spot after your screenshot. Look at the new one.', look: true, halt: true };
    }
    this.driftSkips = 0;

    const listed = a.element ? (this.observation?.elements.get(a.element) ?? null) : this.listedAt(at);
    const live = await this.d.perception.controlAt(at);
    this.check();
    const front = this.observation?.front;
    const target = live?.name ? live : (listed ?? live);
    const name = target?.name || a.why;
    const verb = a.count === 2 ? 'Double-click' : a.button === 'right' ? 'Right-click' : 'Click';
    const action = `${verb}${name ? ` “${name.slice(0, 60)}”` : ''}${front ? ` in ${front.name}` : ''}`;

    const base = { app: front?.app ?? '', title: front?.title ?? '', declared: a.effect, kind: 'click' as const };
    const candidates: UiElement[] = [listed, live].filter((e): e is UiElement => Boolean(e?.name));
    // With no accessible name to check, the model's own description of the click is the best evidence left.
    const verdicts = candidates.length
      ? candidates.map((target) => assess({ ...base, target }))
      : [assess({ ...base, target: { role: 'button', name: a.why } })];
    const refused = await this.guard(verdicts, action, undefined, target?.bounds ?? { x: at.x - 18, y: at.y - 18, width: 36, height: 36 });
    if (refused) return refused;

    if (a.count === 1 && a.button === 'left' && !modifiers.length && (await this.hasCursor(target))) return { text: 'Not needed: this field has the cursor already. Type now.', look: true };

    this.touches((this.trace && this.actedSinceLook ? await this.d.perception.frontWindow() : front) ?? null, hit(live), at);
    this.clickedOn = hit(live);
    this.selected = /^select all\b/i.test(target?.name ?? '');
    return this.perform({ kind: 'click', at, button: a.button, count: a.count, modifiers }, a.why || action,
      a.button === 'left' && /^save\b(?! as)/i.test(target?.name ?? '') ? SAVED : a.button === 'left' && /^close( window)?$/i.test(target?.name ?? '') ? CLOSED : `Clicked${target?.name ? ` "${target.name}" (${target.role})` : ''}.`);
  }

  private async drag(a: Extract<ParsedCall, { name: 'drag' }>['args']): Promise<Outcome> {
    const from = this.where(a.from);
    const to = this.where(a.to);
    const front = this.observation?.front;
    const target = (await this.d.perception.controlAt(to)) ?? this.listedAt(to);
    const refused = await this.guard(
      [assess({ kind: 'drag', app: front?.app ?? '', title: front?.title ?? '', declared: a.effect, target })],
      a.why || 'Drag', undefined, target?.bounds,
    );
    return refused ?? this.perform({ kind: 'drag', from, to }, a.why || 'Drag', 'Dragged.');
  }

  private async context(): Promise<{ front: WindowInfo | null; app: string; name: string; title: string; focused: UiElement | null }> {
    const [front, focused] = await Promise.all([this.d.perception.frontWindow(), this.d.perception.focusedControl()]);
    this.check();
    return { front, app: front?.app ?? '', name: front?.name || 'the active app', title: front?.title ?? '', focused };
  }

  /**
   * The model often selects everything where it means to add a
   * line, which would wipe the text. It is told once. After that the user is asked.
   */
  private wouldWipe(inputs: RiskInput[]): Outcome | null {
    if (this.toldToAdd || !inputs.some(wipes)) return null;
    this.toldToAdd = true;
    return { text: 'Not done: everything is selected, so this would replace the whole text. To add to it, press ctrl+end first, then enter, then type only what is new.', look: true, halt: true };
  }

  private async type(a: Extract<ParsedCall, { name: 'type_text' }>['args']): Promise<Outcome> {
    const ctx = await this.context();
    const base = { app: ctx.app, title: ctx.title, focused: ctx.focused, declared: a.effect };
    const inputs: RiskInput[] = [{ kind: 'type', text: a.text, selected: this.selected, ...base }];
    if (a.submit) inputs.push({ kind: 'keys', combos: [{ modifiers: [], key: 'enter' }], ...base });
    const refused = this.wouldWipe(inputs) ?? await this.guard(
      inputs.map(assess), `Type${a.submit ? ' and press Enter' : ''} in ${ctx.name}`, a.text, ctx.focused?.bounds,
    );
    if (refused) return refused;

    this.touches(ctx.front, ctx.focused, null);
    this.selected = false;
    this.d.overlay.send({ t: 'typing', text: a.text.replace(/\s+/g, ' ').slice(0, 60) });
    const typed = await this.perform({ kind: 'type', text: a.text }, a.why || 'Type', `Typed ${a.text.length} characters.`);
    this.d.overlay.send({ t: 'typing', text: '' });
    if (!typed.halt) this.typed = { text: a.text, window: this.observation?.front?.id ?? '' };
    if (typed.halt || !a.submit) return typed;
    const sent = await this.perform({ kind: 'keys', combos: [{ modifiers: [], key: 'enter' }] }, a.why || 'Press Enter', 'Pressed Enter.');
    return { ...sent, text: `${typed.text} ${sent.text}` };
  }

  private async keys(a: Extract<ParsedCall, { name: 'press_keys' }>['args']): Promise<Outcome> {
    const combos = parseSequence(a.keys as string | string[]);
    const label = combos.map((c) => formatCombo(c, this.d.platform)).join(' ');
    const ctx = await this.context();
    const input: RiskInput = { kind: 'keys', combos, app: ctx.app, title: ctx.title, focused: ctx.focused, declared: a.effect, selected: this.selected };
    if (this.undoing && FILES.test(ctx.app) && combos.some((c) => /^[zy]$/.test(c.key) && /^(ctrl|meta)$/.test(c.modifiers.join()))) return { text: NOT_THERE, look: true, halt: true };
    const verdict = assess(input), on = ctx.focused;
    // Deleting is said with a name. More than that one may be marked, which only the screen shows.
    const what = verdict.action === 'ask' && verdict.category === 'delete' && on?.name && !on.secret && !/^(textbox|document)$/.test(on.role) ? `“${on.name}”, and whatever else is marked with it` : undefined;
    const refused = this.wouldWipe([input]) ?? await this.guard([verdict], `Press ${label} in ${ctx.name}`, what, ctx.focused?.bounds);
    if (refused) return refused;
    this.touches(ctx.front, ctx.focused, null);
    this.selected = followSelection(combos, this.selected).selected;
    const last = combos.at(-1)!;
    const atEnd = last.key === 'end' && !last.modifiers.includes('shift') && /^(textbox|document)$/.test(ctx.focused?.role ?? '');
    const saves = last.key === 's' && /^(ctrl|meta)$/.test(last.modifiers.join());
    const closes = last.key === 'f4' && last.modifiers.join() === 'alt';
    const pastes = last.key === 'v' && /^(ctrl|meta)$/.test(last.modifiers.join()) && FILES.test(ctx.app);
    const r = await this.perform({ kind: 'keys', combos }, a.why || `Press ${label}`, atEnd ? AT_END : saves ? SAVED : closes ? CLOSED : pastes ? PASTED : `Pressed ${label}.`);
    if (pastes && !r.halt) this.opening = true;
    return r;
  }

  /** Finds what is not an app, such as the settings page "sound", the way a person would, and at a pace the menu can follow. */
  private async searchStart(a: { name: string; why: string }): Promise<Outcome> {
    const why = a.why || `Look for ${a.name}`;
    const step = async (name: 'press_keys' | 'type_text', args: object, pause: number): Promise<Outcome> => {
      const call = parseCall(name, JSON.stringify({ ...args, why }));
      const r = call.name === 'press_keys' ? await this.keys(call.args) : call.name === 'type_text' ? await this.type(call.args) : null;
      if (!r?.halt) await this.d.sleep(pause, this.turn.signal);
      return r!;
    };
    let r = await step('press_keys', { keys: ['win'] }, 700);
    if (!r.halt) r = await step('type_text', { text: a.name }, 1200);
    if (!r.halt) r = await step('press_keys', { keys: ['enter'] }, 700);
    return r.halt ? r : { text: `No app is called "${a.name}". Searched the Start menu for it and pressed Enter.`, look: true };
  }

  private async open(a: { name: string; why: string }): Promise<Outcome> {
    const refused = await this.guard([assess({ kind: 'open', name: a.name, app: '', title: '' })], `Open ${a.name}`);
    if (refused) return refused;
    this.phase('acting', a.why || `Open ${a.name}`);
    this.actedAt = Date.now();
    this.opening = true;
    const r = await this.d.apps.open(a.name);
    this.actedSinceLook = true;
    this.selected = false;
    this.log('action', `Open ${r.name}`, r.ok ? 'done' : r.message);
    // It asked for the Start menu in the first place, and gets it when the quick way finds nothing.
    if (!r.ok && this.d.platform === 'win32') return this.searchStart(a);
    this.touch = { front: null, control: null };
    this.touchedAt = null;
    return { text: r.message, look: true, halt: !r.ok };
  }

  private draw(a: Extract<ParsedCall, { name: 'draw' }>['args']): Outcome {
    if (this.d.overlay.able === false) return { text: 'This desktop cannot show drawings. Tell the user in words where it is.', look: false };
    const shapes: Shape[] = [];
    for (const s of a.shapes) {
      const e = s.element ? this.observation?.elements.get(s.element) : undefined;
      if (s.element && !e) throw new Error(`Control "${s.element}" is not in the latest list.`);
      const p = this.where(e ? { element: s.element } : s);
      const q = s.x2 !== undefined && s.y2 !== undefined ? this.where({ x: s.x2, y: s.y2 }) : null;
      const label = s.label;
      if (s.kind === 'text') shapes.push({ kind: 'text', ...p, text: label ?? '' });
      else if (s.kind === 'arrow') {
        const from = q ? p : { x: p.x - 90, y: p.y - 70 };
        const tip = q ?? p;
        shapes.push({ kind: 'arrow', x1: from.x, y1: from.y, x2: tip.x, y2: tip.y, label });
      } else if (s.kind === 'box') {
        const r = e?.bounds ?? (q
          ? { x: Math.min(p.x, q.x), y: Math.min(p.y, q.y), width: Math.abs(q.x - p.x), height: Math.abs(q.y - p.y) }
          : { x: p.x - 40, y: p.y - 20, width: 80, height: 40 });
        shapes.push({ kind: 'box', ...r, label });
      } else {
        // Around a control, an oval that clears its corners without swallowing the neighbours.
        const r = q ? Math.max(16, Math.hypot(q.x - p.x, q.y - p.y)) : 34;
        shapes.push({ kind: 'circle', ...p, rx: e ? e.bounds.width * 0.56 + 10 : r, ry: e ? e.bounds.height * 0.7 + 8 : r, label });
      }
    }
    this.d.overlay.send({ t: 'draw', shapes, replace: !a.keep });
    return { text: shapes.length ? 'Drawn on the user’s screen.' : 'Cleared.', look: false };
  }

  private async perform(op: DesktopOp, label: string, done: string): Promise<Outcome> {
    this.check();
    this.phase('acting', label);
    this.d.overlay.send({ t: 'mode', mode: 'working' });
    this.actedAt = Date.now();
    const r = await this.d.input.perform(op, label, this.turn.signal);
    this.actedSinceLook = true;
    this.log('action', label, r.ok ? 'done' : r.code);
    if (r.ok) {
      // What comes next may depend on what this moved the keyboard to.
      await this.d.sleep(op.kind === 'click' || op.kind === 'keys' ? 40 : 8, this.turn.signal);
      return { text: done, look: true };
    }
    this.check();
    const partial = r.typed ? ` ${r.typed} characters had already been typed.` : '';
    if (r.code === 'user') {
      return { text: `Interrupted: the user moved the mouse, so this step may not have finished.${partial} Check the screen.`, look: true, halt: true };
    }
    return { text: `Error: ${r.message}${partial}`, look: true, halt: true };
  }

  // ---- Asking --------------------------------------------------------------------

  /** Returns an outcome when the action must not happen, or null to go ahead. */
  private async guard(verdicts: Verdict[], action: string, detail?: string, rect?: { x: number; y: number; width: number; height: number }): Promise<Outcome | null> {
    const refuse = verdicts.find((v) => v.action === 'refuse');
    if (refuse) {
      this.log('approval', action, 'refused');
      return { text: `Refused: ${refuse.reason}`, look: true, halt: true };
    }
    // What has consequences is looked at every time, also when the user allowed it for good.
    if (verdicts.some((v) => v.action !== 'allow')) {
      this.trace?.cut();
      // It was harmless when it was learnt. Now it is not, so somebody has to look first.
      if (this.byHeart) return { text: `Not done from memory, because it has consequences: ${action}.`, look: true, halt: true };
    }
    const policy = this.d.settings().approvals;
    const needs = (c: Category): boolean => this.timed || ALWAYS_ASK.includes(c) || policy[c as keyof typeof policy] !== 'allow';
    this.weight = verdicts.flatMap((v) => (v.action === 'ask' ? [v.category] : []))[0] ?? this.weight;
    const ask = verdicts.find((v) => v.action === 'ask' && needs(v.category));
    if (!ask || ask.action !== 'ask') return null;

    const id = uid();
    // Locked while the question is up, so the agent cannot click its own Approve button.
    this.d.input.disarm();
    this.d.overlay.send({ t: 'mode', mode: 'asking' });
    if (rect) this.d.overlay.send({ t: 'target', rect });
    this.d.update({ approval: { id, category: ask.category, action, detail, reason: ask.reason } });
    this.phase('approval', 'Waiting for your OK');
    const back = this.d.reveal();
    this.d.speech.say(`${action}? ${ask.reason}`, 'prompt');

    const yes = await new Promise<boolean>((resolve) => {
      this.pendingApproval = { id, resolve };
    });
    this.pendingApproval = null;
    this.d.speech.hush();
    this.d.update({ approval: null });
    await (await back)();
    this.d.overlay.send({ t: 'target', rect: null });
    this.log('approval', action, yes ? 'approved' : 'declined');
    this.check();
    await this.d.input.arm();
    if (yes) return null;
    return { text: 'The user declined this action. Do not try it another way. Ask what they would like instead, or carry on without it.', look: true, halt: true };
  }

  private async ask(text: string, options: string[]): Promise<string> {
    const id = uid();
    this.d.input.disarm();
    this.d.overlay.send({ t: 'mode', mode: 'asking' });
    this.say('agent', text);
    this.d.update({ question: { id, text, options } });
    this.phase('question', 'Waiting for your answer');
    const back = this.d.reveal();
    this.d.speech.say(text, 'prompt');
    const answer = await new Promise<string>((resolve) => {
      this.pendingQuestion = { id, resolve };
    });
    this.pendingQuestion = null;
    this.d.speech.hush();
    this.d.update({ question: null });
    await (await back)();
    this.check();
    await this.d.input.arm();
    return answer;
  }

  private async confirmContinue(question: string): Promise<void> {
    const answer = await this.ask(question, ['Keep going', 'Stop']);
    if (/^(stop|no|cancel|quit)\b/i.test(answer.trim())) {
      this.stop();
      throw new Interrupted();
    }
  }

  // ---- Reporting --------------------------------------------------------------------

  private phase(phase: Phase, status: string): void {
    this.d.update({ phase, status });
  }

  private say(role: ChatMessage['role'], text: string, fix?: ChatMessage['fix'], files: Given[] = []): void {
    const m: ChatMessage = { id: uid(), role, text, fix, ...(files.length && { files: files.map((f) => ({ id: uid(), name: f.name, kind: f.kind, ...(f.kind === 'image' && { thumb: f.thumb }) })) }) };
    this.d.update({ messages: [...this.d.state().messages, m].slice(-80) });
  }

  private log(kind: 'action' | 'approval', text: string, outcome: string): void {
    this.d.journal.write({ kind, text, outcome, app: this.observation?.front?.app, screenshot: this.observation?.images[0] });
  }

  private fail(err: unknown): void {
    const known = err instanceof ModelError;
    const { until } = this.d.state().claude;
    const text = (known && err.kind === 'limit' && until > Date.now() ? `Your Claude limit is used up until ${clock(until)}.` : err instanceof Error ? err.message : 'Something went wrong.') + (known && err.kind === 'rejected' && err.detail ? ` (${err.detail})` : '');
    this.say('error', text, known ? (err.kind === 'signed-out' ? 'model' : undefined) : /permission|allow|recording|monitoring/i.test(text) ? 'permissions' : undefined);
    this.d.journal.write({ kind: 'error', text });
  }
}