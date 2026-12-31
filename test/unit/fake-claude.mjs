// Stands in for Claude Code. What it is asked decides how it behaves.
import { existsSync, rmSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import { createInterface } from 'node:readline';

const args = process.argv.slice(2);
const mark = join(process.env.CLAUDE_CONFIG_DIR ?? '.', 'signed-in');
const out = (o) => process.stdout.write(`${JSON.stringify(o)}\n`);

if (args[0] === 'auth') {
  if (args[1] === 'login') writeFileSync(mark, '');
  if (args[1] === 'logout') rmSync(mark, { force: true });
  if (args[1] === 'status') {
    const loggedIn = existsSync(mark);
    process.stdout.write(JSON.stringify(loggedIn ? { loggedIn, authMethod: 'claude.ai', subscriptionType: process.env.TEST_PLAN ?? 'pro' } : { loggedIn, authMethod: 'none' }));
    process.exitCode = loggedIn ? 0 : 1;
  }
} else {
  let n = 0;
  out({ type: 'system', subtype: 'init' });
  createInterface({ input: process.stdin }).on('line', (line) => {
    const asked = JSON.parse(line);
    if (asked.request?.subtype === 'interrupt') {
      out({ type: 'control_response', response: { subtype: 'success', request_id: asked.request_id } });
      return out({ type: 'result', is_error: true, result: '' });
    }
    if (asked.type === 'control_request') {
      const all = ['low', 'medium', 'high', 'xhigh', 'max'], one = (value, displayName, more = {}) => ({ value, displayName, resolvedModel: `claude-${displayName.toLowerCase().replace(/[ .]/g, '-')}`, supportedEffortLevels: all, ...more });
      return out({ type: 'control_response', response: { subtype: 'success', response: { models: [
        one('default', 'Default', { resolvedModel: 'claude-opus-5-6' }), one('opus', process.env.TEST_NEWER ? 'Opus 5.7' : 'Opus 5.6'), one('fable', 'Fable 5.2'), one('sonnet', 'Sonnet 5.6'), one('haiku', 'Haiku 5.5'), one('opus[1m]', 'Opus with a long memory'),
        one('claude-opus-5-7', 'Opus 5.7', { overflow: true }), one('claude-opus-4-6', 'Opus 4.6', { overflow: true, supportedEffortLevels: ['low', 'medium', 'high', 'max'] }), one('claude-haiku-4-5', 'Haiku 4.5', { overflow: true, supportedEffortLevels: undefined }), one('claude-fable-5-1', 'Fable 5.1', { overflow: true }),
      ] } } });
    }
    const { content } = asked.message;
    const text = content.at(-1).text;
    n++;
    const answer = (said) => {
      for (const part of said.match(/[\s\S]{1,9}/g)) out({ type: 'stream_event', event: { delta: { type: 'text_delta', text: part } } });
      out({ type: 'result', is_error: false, result: said });
    };
    const fail = (error, result) => {
      out({ type: 'assistant', error, message: {} });
      out({ type: 'result', is_error: true, result });
    };
    if (text.includes('SILENT')) return;
    if (text.includes('CRASH')) process.exit(3);
    if (text.includes('LIMIT')) {
      out({ type: 'rate_limit_event', rate_limit_info: { status: 'rejected', resetsAt: Math.round(Date.now() / 1000) + 3600 } });
      return fail('rate_limit', "You've hit your limit");
    }
    if (text.includes('NEARLY')) out({ type: 'rate_limit_event', rate_limit_info: { status: 'allowed_warning', unifiedWindows: { five_hour: { utilization: 0.99, resetsAt: Math.round(Date.now() / 1000) + 600 } } } });
    if (text.includes('OTHERS')) out({ type: 'rate_limit_event', rate_limit_info: { status: 'allowed', unifiedWindows: { five_hour: { utilization: 0.5 }, seven_day_opus: { utilization: 1, resetsAt: Math.round(Date.now() / 1000) + 600 } } } });
    if (text.includes('EXPIRED')) return fail('authentication_failed', 'Please run /login');
    if (text.includes('OFFLINE')) return [1, 2].forEach((attempt) => out({ type: 'system', subtype: 'api_retry', attempt, error: 'server_error' }));
    if (text.includes('ARGS')) return answer(JSON.stringify({ done: JSON.stringify({ args, env: Object.keys(process.env).filter((k) => /^(ANTHROPIC|CLAUDE)/i.test(k)).sort() }) }));
    answer(JSON.stringify({ done: `${n}: ${content.length - 1} pictures, ${text}` }));
  });
}
