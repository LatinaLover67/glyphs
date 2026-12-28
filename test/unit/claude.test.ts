import assert from 'node:assert/strict';
import { createHash } from 'node:crypto';
import { existsSync, mkdirSync, mkdtempSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { after, test } from 'node:test';
import { fileURLToPath } from 'node:url';
import type { ClaudeState } from '../../src/shared/state.ts';
import { canThink } from '../../src/shared/state.ts';
import type { Turn } from '../../src/services/agent/conversation.ts';
import { parseCall } from '../../src/services/agent/tools.ts';
import { Claude, type ClaudeOptions } from '../../src/services/claude/claude.ts';
import { reason } from '../../src/services/claude/session.ts';
import { readModels } from '../../src/services/claude/models.ts';
import { included, packageFor, SILENCE_MS, type Choice } from '../../src/services/claude/spec.ts';
import { defaultSettings, mergeSettings } from '../../src/shared/settings.ts';
import { announcedBy, instructions, readClaude, tell } from '../../src/services/claude/talk.ts';
import { ModelError } from '../../src/services/local/errors.ts';

const fake = fileURLToPath(new URL('./fake-claude.mjs', import.meta.url));
const root = mkdtempSync(join(tmpdir(), 'glyphs-claude-'));
after(() => rmSync(root, { recursive: true, force: true, maxRetries: 10, retryDelay: 100 }));

const args = (r: ReturnType<typeof readClaude>, i = 0) => JSON.parse(r.calls[i]!.arguments) as Record<string, unknown>;
const user = (text: string): Turn => ({ role: 'user', text });
const seen = (text = '', images = ['data:image/jpeg;base64,AAAA']): Turn => ({ role: 'observation', text, images });
const kind = (k: string) => (e: unknown) => e instanceof ModelError && e.kind === k;

let made = 0;
function rig(over: Partial<ClaudeOptions> = {}, signedIn = true) {
  const dir = join(root, String(made++));
  mkdirSync(join(dir, 'account'), { recursive: true });
  if (signedIn) writeFileSync(join(dir, 'account', 'signed-in'), '');
  const states: ClaudeState[] = [];
  const claude = new Claude({ dir, fetch: async () => { throw new Error('nothing may be fetched'); }, onState: (s) => states.push(s), program: { exe: process.execPath, args: [fake] }, ...over });
  const next = (turns: Turn[], signal = new AbortController().signal, taught: string[] = []) => claude.next({ turns, taught }, () => {}, signal);
  return { dir, claude, states, next };
}

// ---- What is said ----------------------------------------------------------------------------

test('an answer becomes our own tools, with positions, effects and what they are for', () => {
  const r = readClaude('{"say":"Sending the reply","do":[["click",960,540],["type","send"],["key","ctrl+a"],["click",1920,0,"send"],["scroll",0,1080,"up",3],["open","Google Docs"],["drag",0,0,192,108],["wait",99]]}');
  assert.equal(r.next, 'Sending the reply');
  assert.deepEqual(r.calls.map((c) => c.name), ['click', 'type_text', 'press_keys', 'click', 'scroll', 'open_app', 'drag', 'wait']);
  assert.deepEqual(args(r), { x: 500, y: 500, why: 'Sending the reply' });
  assert.equal(args(r, 1).text, 'send');
  assert.equal(args(r, 1).effect, undefined);
  assert.equal(args(r, 3).effect, 'send');
  assert.deepEqual(args(r, 6).to, { x: 100, y: 100 });
  assert.equal(args(r, 7).seconds, 30);
  for (const c of r.calls) parseCall(c.name, c.arguments);
});

test('answers, questions and garbled replies', () => {
  assert.deepEqual(readClaude('{"done":"You need 2 lemons."}'), { text: 'You need 2 lemons.', calls: [], next: '' });
  assert.equal(readClaude('Just words.').text, 'Just words.');
  const q = readClaude('{"ask":"Which Dana?","options":["Dana A","Dana B"]}');
  assert.equal(q.calls[0]!.name, 'ask_user');
  parseCall('ask_user', q.calls[0]!.arguments);
  // Cut off or senseless: neither an answer nor a move, so it is asked again.
  for (const bad of ['{"say":"Go on","do":[["click",1', '{"say":"Go on","do":[["dance"]]}', '{"say":"Go on","do":[["click","here"]]}', '{}']) assert.deepEqual(readClaude(bad), { text: '', calls: [], next: '' });
  assert.equal(readClaude('{"say":"x","do":[["key","tab"],["dance"],["key","enter"]]}').calls.length, 1);
});

test('the next move is announced as soon as it is there', () => {
  assert.equal(announcedBy('{"say":"Opening Set'), '');
  assert.equal(announcedBy('{"say":"Opening \\"Set\\"","do":[["cl'), 'Opening "Set"');
});

test('a fresh Claude hears the whole story, a present one only the news', () => {
  const turns: Turn[] = [user('Add tea'), { role: 'assistant', text: '', calls: [{ id: '1', name: 'click', arguments: '{}' }], did: 'Click the list' }, { role: 'tool', callId: '1', name: 'click', text: 'Clicked.' }, { role: 'tool', callId: '2', name: 'x', text: 'Error: no such place' }, seen('old', []), seen('Notepad is in front.')];
  const text = (c: ReturnType<typeof tell>) => (c.at(-1) as { text: string }).text;
  const whole = tell(turns, { fresh: true, taught: ['tea means green tea'] });
  assert.equal(whole[0]!.type, 'image');
  assert.equal(text(whole), 'The user taught you this, so follow it:\n- tea means green tea\nUser: Add tea\nYou did: Click the list\nError: no such place\nNotepad is in front.');
  assert.equal(text(tell(turns.slice(1), { fresh: false })), 'Error: no such place\nNotepad is in front.');
  assert.equal(text(tell([seen()], { fresh: false })), 'The screen now.');
});

test('the instructions name the right computer', () => {
  assert.match(instructions('win32'), /Windows 11/);
  assert.match(instructions('darwin'), /a Mac for its user[\s\S]*cmd\+c/);
});

// ---- The program behind it ---------------------------------------------------------------------

test('it is found signed in or not, and only a Claude plan counts', async () => {
  const yes = rig(), no = rig({}, false);
  const asking = [yes.claude.refresh(), no.claude.refresh()];
  assert.equal(yes.claude.state.status, 'checking', 'so that nobody is told to sign in who is signed in');
  await yes.claude.settled();
  assert.equal(yes.claude.state.status, 'ready');
  await Promise.all(asking);
  assert.deepEqual([yes.claude.state.status, yes.claude.state.plan, no.claude.state.status], ['ready', 'pro', 'signed-out']);
  assert.equal(rig({ platform: 'freebsd' }).claude.state.status, 'unsupported');
  await no.claude.connect();
  assert.equal(no.claude.state.status, 'ready');
  assert.ok(no.states.some((s) => s.status === 'signing-in'));
  await no.claude.disconnect();
  assert.equal(no.claude.state.status, 'signed-out');
  assert.equal(existsSync(join(no.dir, 'account')), false);
});

test('it is fetched once, checked and unpacked', async () => {
  const data = Buffer.from('the package');
  const file = { name: 'c.tgz', url: 'https://example.test/c.tgz', size: data.length, sha256: `sha512-${createHash('sha512').update(data).digest('base64')}` };
  const unpack = async (_: string, into: string) => writeFileSync(join(into, 'claude.exe'), '');
  const good = rig({ program: undefined, platform: 'win32', file, unpack, fetch: (async () => new Response(data)) as typeof fetch }, false);
  assert.equal(good.claude.state.status, 'absent');
  await good.claude.connect(); // the unpacked file is empty, so signing in cannot work here
  assert.ok(good.states.some((s) => s.status === 'installing'));
  assert.equal(good.claude.state.status, 'signed-out');
  assert.match(good.claude.state.error, /Connecting did not work|not finished/);
  const other = rig({ program: undefined, platform: 'win32', file, unpack, fetch: (async () => new Response(Buffer.from('another one'))) as typeof fetch }, false);
  await other.claude.connect();
  assert.equal(other.claude.state.status, 'absent');
  assert.match(other.claude.state.error, /not the file it should be/);
  for (const p of ['win32-x64', 'win32-arm64', 'darwin-arm64', 'darwin-x64', 'linux-x64', 'linux-arm64']) assert.match(packageFor(...(p.split('-') as [string, string]))!.sha256, /^sha512-.{86}==$/);
});

test('one conversation per task, and only the news each time', async () => {
  const { claude, next } = rig();
  await claude.refresh();
  claude.wake();
  const turns = [user('Add tea'), seen('first')];
  const one = await next(turns);
  assert.equal(one.text, '1: 1 pictures, User: Add tea\nfirst');
  turns.push({ role: 'assistant', text: one.text, calls: [] }, user('Now coffee'), seen('second'));
  assert.equal((await next(turns)).text, '2: 1 pictures, User: Now coffee\nsecond');
  claude.rest();
  turns.push(seen('third'));
  assert.match((await next(turns)).text, /^1: 1 pictures, User: Add tea\nYou: 1: [\s\S]*User: Now coffee\nthird$/);
  claude.stop();
});

test('it has no tools, saves nothing, and no key or setting of this computer reaches it', async () => {
  process.env.ANTHROPIC_API_KEY = 'not-for-glyphs';
  process.env.CLAUDE_CODE_USE_BEDROCK = '1';
  try {
    const { claude, next, dir } = rig();
    const { args: given, env } = JSON.parse((await next([user('ARGS')])).text) as { args: string[]; env: string[] };
    claude.stop();
    assert.equal(given[given.indexOf('--tools') + 1], '');
    assert.equal(given[given.indexOf('--setting-sources') + 1], '');
    assert.ok(given.includes('--no-session-persistence') && given.includes('--strict-mcp-config'));
    assert.equal(given[given.indexOf('--model') + 1], 'claude-sonnet-5-6');
    assert.deepEqual(env, ['CLAUDE_CODE_DISABLE_NONESSENTIAL_TRAFFIC', 'CLAUDE_CONFIG_DIR']);
    assert.ok(existsSync(join(dir, 'empty')));
  } finally {
    delete process.env.ANTHROPIC_API_KEY;
    delete process.env.CLAUDE_CODE_USE_BEDROCK;
  }
});

test('at the limit it is left alone until it is over, and extra use is never started', async () => {
  const { claude, next } = rig();
  await claude.refresh();
  await assert.rejects(next([user('LIMIT')]), kind('limit'));
  assert.ok(claude.state.until > Date.now() + 50 * 60_000);
  assert.equal(canThink({ claude: claude.state }), false);
  await assert.rejects(next([user('hello')]), kind('limit'));
  // Almost at the limit: this answer still counts, the next question is not asked.
  const near = rig();
  assert.match((await near.next([user('NEARLY')])).text, /NEARLY/);
  await assert.rejects(near.next([user('hello')]), kind('limit'));
  near.claude.stop();
  // The limit of another model is none of our business.
  const others = rig();
  await others.next([user('OTHERS')]);
  assert.match((await others.next([user('OTHERS'), user('hello')])).text, /hello/);
  others.claude.stop();
});

test('signed out, offline, broken down and stopped are told apart, and it recovers', async () => {
  const { claude, next } = rig();
  await claude.refresh();
  await assert.rejects(next([user('OFFLINE')]), kind('offline'));
  await assert.rejects(next([user('CRASH')]), kind('stopped'));
  const stop = new AbortController(), hung = next([user('SILENT')], stop.signal);
  setTimeout(() => stop.abort(), 100);
  await assert.rejects(hung, kind('aborted'));
  assert.match((await next([user('hello')])).text, /hello/);
  claude.rest();
  await assert.rejects(next([user('EXPIRED')]), kind('signed-out'));
  assert.equal(claude.state.status, 'signed-out');
  claude.stop();
  await assert.rejects(rig({ online: () => false }).next([user('hello')]), kind('offline'));
  assert.deepEqual(['API Error: 529 overloaded', 'getaddrinfo ENOTFOUND', 'Invalid API key', 'something else'].map(reason), ['offline', 'offline', 'signed-out', 'stopped']);
});

test('the chosen model and effort are used, from the next step on, and the story goes along', async () => {
  let choice: Choice = { model: 'sonnet', effort: 'low' };
  const { claude, next } = rig({ choice: () => choice });
  await claude.refresh();
  claude.wake();
  const given = async (turns: Turn[]): Promise<string> => {
    const { args: a } = JSON.parse((await next(turns)).text) as { args: string[] };
    return `${a[a.indexOf('--model') + 1]} ${a[a.indexOf('--effort') + 1]}`;
  };
  const turns = [user('ARGS please')];
  assert.equal(await given(turns), 'claude-sonnet-5-6 low');
  choice = { model: 'opus', effort: 'max' };
  claude.changed();
  turns.push(seen('in the middle of a task'));
  // It is a new conversation, so it has to hear the request again. That is what makes this one answer at all.
  assert.equal(await given(turns), 'claude-opus-5-6 max');
  claude.rest();
  choice = { model: 'haiku', effort: 'medium' };
  claude.changed(); // the one that was started ahead is of the wrong kind now
  assert.equal(await given([user('ARGS again')]), 'claude-haiku-5-5 medium');
  claude.stop();
});

test('it finds the models of the plan by itself, and never uses one that costs extra', async () => {
  let choice: Choice = { model: 'fable', effort: 'xhigh' };
  const used = async (r: ReturnType<typeof rig>): Promise<string> => {
    const { args: a } = JSON.parse((await r.next([user('ARGS')])).text) as { args: string[] };
    r.claude.rest();
    return `${a[a.indexOf('--model') + 1]} ${a.includes('--effort') ? a[a.indexOf('--effort') + 1] : 'none'}`;
  };
  process.env.TEST_NEWER = '1';
  const names = (r: ReturnType<typeof rig>) => r.claude.state.models.map((m) => (m.older ? `(${m.name})` : m.name)).join();
  const listed = async (r: ReturnType<typeof rig>): Promise<void> => { for (let i = 0; i < 300 && !names(r).includes('5.7'); i++) await new Promise((ok) => setTimeout(ok, 10)); };
  const pro = rig({ choice: () => choice });
  assert.equal(names(pro), 'Opus 5.6,Sonnet 5.6,Haiku 5.5', 'before it has asked');
  await pro.claude.refresh();
  assert.equal(await used(pro), 'claude-opus-5-6 xhigh', 'Fable costs extra on this plan, so Opus answers');
  await listed(pro);
  assert.equal(names(pro), 'Opus 5.7,Sonnet 5.6,Haiku 5.5,(Opus 4.6),(Haiku 4.5)');
  assert.equal(pro.claude.state.model, 'opus');
  assert.equal(await used(pro), 'claude-opus-5-7 xhigh', 'one that came out after Glyphs');
  choice = { model: 'claude-opus-4-6', effort: 'xhigh' };
  assert.equal(await used(pro), 'claude-opus-4-6 high', 'the next lower effort it has');
  choice = { model: 'claude-haiku-4-5', effort: 'low' };
  assert.equal(await used(pro), 'claude-haiku-4-5 none');
  choice = { model: 'claude-sonnet-3', effort: 'low' };
  assert.equal(await used(pro), 'claude-sonnet-5-6 low', 'gone, so the newest of its kind');
  choice = { model: 'claude-fable-5-1', effort: 'low' };
  assert.equal(await used(pro), 'claude-opus-5-7 low');
  pro.claude.stop();
  process.env.TEST_PLAN = 'max';
  try {
    const max = rig({ choice: () => choice });
    await max.claude.refresh();
    await listed(max);
    assert.equal(names(max), 'Opus 5.7,Fable 5.2,Sonnet 5.6,Haiku 5.5,(Opus 4.6),(Haiku 4.5),(Fable 5.1)');
    assert.equal(await used(max), 'claude-fable-5-1 low');
    choice = { model: 'fable', effort: 'low' };
    assert.equal(await used(max), 'claude-fable-5-2 low');
    max.claude.stop();
  } finally {
    delete process.env.TEST_PLAN;
    delete process.env.TEST_NEWER;
  }
  // What is not known for sure to be included is not offered.
  for (const [id, plan, ok] of [['fable', 'pro', false], ['claude-fable-6', 'pro', false], ['brandnew', 'pro', false], ['fable', 'team', false], ['fable', '', false], ['fable', 'ultra', true], ['fable', 'enterprise', true], ['claude-opus-4-8', 'pro', true]] as const) assert.equal(included(id, plan), ok, `${id} ${plan}`);
  assert.deepEqual(readModels('nonsense'), []);
});

test('it notices when the chosen model keeps the user waiting, and which one would not', async () => {
  let choice: Choice = { model: 'sonnet', effort: 'high' };
  const { claude, next } = rig({ choice: () => choice });
  await claude.refresh();
  for (let i = 0; i < 5; i++) await next([user('hello')]);
  assert.equal(claude['pace'].ms.length, 5);
  assert.equal(claude.quicker, null, 'it is quick enough');
  const { as } = claude['pace'], slow = (...ms: number[]) => { claude['pace'] = { as, ms }; return claude.quicker; };
  assert.equal(slow(5000, 5000, 5000), null, 'too few to tell');
  assert.equal(slow(900, 1000, 9000, 1100, 1200), null, 'one that took long says nothing');
  assert.deepEqual(slow(5100, 4800, 1000, 5200), { as: 'claude-sonnet-5-6/high', now: 'Sonnet 5.6', seconds: 5, name: 'Opus 5.6' });
  choice = { model: 'opus', effort: 'low' };
  claude.changed();
  assert.equal(claude.quicker, null, 'that was another one');
  await next([user('hello')]);
  assert.deepEqual([claude['pace'].as, claude['pace'].ms.length], ['claude-opus-5-6/low', 1]);
  claude['pace'].ms = [5000, 5000, 5000, 5000];
  assert.equal(claude.quicker, null, 'there is nothing quicker');
  claude.stop();
});

test('one is kept ready for as long as Glyphs runs, and is a fresh one after the computer has slept', async () => {
  const { claude, next } = rig({ stay: () => true, idleMs: 40 });
  await claude.refresh();
  claude.wake();
  await new Promise((r) => setTimeout(r, 150));
  assert.ok(claude['ready'], 'after a while without any request');
  const before = claude['ready'];
  claude.renew();
  assert.ok(claude['ready'] && claude['ready'] !== before);
  assert.match((await next([user('hello')])).text, /^1: .*hello/);
  claude.stop();
  const other = rig({ idleMs: 40 });
  await other.claude.refresh();
  other.claude.wake();
  await new Promise((r) => setTimeout(r, 150));
  assert.equal(other.claude['ready'], null, 'where there is little memory it is closed');
});

test('a limit of one model is over when another is chosen, a limit of the plan is not', async () => {
  let choice: Choice = { model: 'opus', effort: 'low' };
  const own = rig({ choice: () => choice });
  await own.next([user('OTHERS')]); // here it is the chosen model that is used up
  assert.ok(own.claude.state.until > Date.now());
  choice = { model: 'sonnet', effort: 'low' };
  own.claude.changed();
  assert.equal(own.claude.state.until, 0);
  assert.match((await own.next([user('hello')])).text, /hello/);
  await own.next([user('NEARLY')]);
  choice = { model: 'haiku', effort: 'low' };
  own.claude.changed();
  assert.ok(own.claude.state.until > Date.now());
  own.claude.stop();
});

test('with more effort, silence is allowed to last longer', () => {
  const all = (['low', 'medium', 'high', 'xhigh', 'max'] as const).map((e) => SILENCE_MS[e]);
  assert.deepEqual(all, all.toSorted((a, b) => a - b));
  assert.deepEqual(defaultSettings().claude, { model: 'opus', effort: 'low', slow: '' });
  for (const bad of ['default', 'opus[1m]', '--help', 'Opus', '']) assert.throws(() => mergeSettings(defaultSettings(), { claude: { model: bad } }), bad);
});

