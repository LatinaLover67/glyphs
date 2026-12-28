import type { Settings } from '../../shared/settings.ts';
import type { ModelInfo } from '../../shared/state.ts';
import type { RemoteFile } from '../local/spec.ts';

/** Claude Code, exactly as Anthropic publishes it on npm. Pinned: a new version is tried out before it gets here. */
export const VERSION = '2.1.356';

export type Choice = Pick<Settings['claude'], 'model' | 'effort'>;

/** `is` is the exact one behind the name. */
export interface Model extends ModelInfo { is: string }

export const EFFORTS: Choice['effort'][] = ['low', 'medium', 'high', 'xhigh', 'max'];

/** Until Claude Code has said which ones there are, and when it does not say. */
export const KNOWN: Model[] = [['opus', 'Opus 5.6', 'claude-opus-5-6'], ['sonnet', 'Sonnet 5.6', 'claude-sonnet-5-6'], ['fable', 'Fable 5.2', 'claude-fable-5-2'], ['haiku', 'Haiku 5.5', 'claude-haiku-5-5']]
  .map(([id, name, is]) => ({ id: id!, name: name!, is: is!, older: false, efforts: EFFORTS }));

/** "claude-opus-5-5" belongs to "opus". Limits go by this. */
export const familyOf = (id: string): string => (id.startsWith('claude-') ? id.split('-')[1]! : id);

/**
 * Whether a model is part of the plan. Claude Code lists Fable on every plan, but
 * on some it is paid for with usage credits, and a program like this one is not
 * asked before they are spent. So what is not known to be included is left out.
 */
export const included = (id: string, plan: string): boolean => /^(haiku|sonnet|opus)$/.test(familyOf(id)) || /^(max|ultra|enterprise)/i.test(plan);

/** It can answer, and that is all: no tools, no settings, no saved chats. */
export const ONLY_WORDS = ['--input-format', 'stream-json', '--output-format', 'stream-json', '--verbose', '--tools', '', '--strict-mcp-config', '--setting-sources', '', '--disable-slash-commands', '--no-session-persistence'];

/** Silence for this long means that the line is dead. While it thinks it says nothing, and with more effort it thinks for longer. */
export const SILENCE_MS: Record<Choice['effort'], number> = { low: 15_000, medium: 20_000, high: 40_000, xhigh: 60_000, max: 120_000 };

const file = (system: string, size: number, sha512: string): RemoteFile => {
  const name = `claude-code-${system}-${VERSION}.tgz`;
  return { name, url: `https://registry.npmjs.org/@anthropic-ai/claude-code-${system}/-/${name}`, size, sha256: `sha512-${sha512}` };
};

const PACKAGES: Record<string, RemoteFile> = {
  'win32-x64': file('win32-x64', 168_599_753, '8zNgZhyt54ncy7yQpqnK7f5ZNBACpmLijnEohBpgChobrZbwhKlZDGkpU5P7Ymp35HmX23hrC1hP8rYJbaz+TA=='),
  'win32-arm64': file('win32-arm64', 169_702_244, 'HOyjS1B+vn6XYKg4Yz3rPVGCKJNGIWRemw6R8JOBFR6TmJHVYq2gsU9IRntYECjn2QygB7I/getdlOSYXPEy9g=='),
  'linux-x64': file('linux-x64', 165_709_174, '2W8x6NR8us99lXuCtbO4Uh78MgkbZF6HUWifwXgqMH/tpctJkHs0KTwYgF6cfM1V+AaYB41bNuLNuaSXu8ztIg=='),
  'linux-arm64': file('linux-arm64', 170_251_959, 'bHduv7xyHNhylRbFt31xNdbvCVSKyE0CA05vvMjupdlDqO4lzwAS7EVnQ8v5s8rQnPy6SL2eYLa3ePFgaguN7w=='),
  'darwin-arm64': file('darwin-arm64', 160_539_571, 'kS34aCCJFh2h9BS38WR7iR7yItjjSBRinFx+yuk4kF9mRX7LNrGLFvtlCyWRfwuEDOys0VMdQgB0TLQRfrD6zg=='),
  'darwin-x64': file('darwin-x64', 159_631_727, 'krWzv6JGUNKLEtmAIICGdgW+s5usY+8I8uMnvrJVu03PurB7oLAvMB5tVeXn1Ufp8GANGXnyRVmmRy+6X+olVQ=='),
};

export const packageFor = (platform: string, arch: string): RemoteFile | undefined => PACKAGES[`${platform}-${arch}`];
