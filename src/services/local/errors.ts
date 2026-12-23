export type ErrorKind = 'missing' | 'stopped' | 'memory' | 'rejected' | 'timeout' | 'aborted' | 'bad-output' | 'offline' | 'limit' | 'signed-out';

const FRIENDLY: Record<ErrorKind, string> = {
  missing: 'The part for voice is not downloaded yet.',
  stopped: 'The model stopped working.',
  memory: 'There is not enough free memory for this. Close a game or another heavy app, then try again.',
  rejected: 'The model rejected the request.',
  timeout: 'The model took too long to answer.',
  aborted: 'Stopped.',
  'bad-output': 'The model replied in a form that could not be used.',
  offline: 'Claude cannot be reached. Glyphs needs the internet to think.',
  limit: 'Your Claude limit is used up for now.',
  'signed-out': 'Claude is not connected. Sign in once, and Glyphs can think.',
};

export class ModelError extends Error {
  readonly kind: ErrorKind;
  /** The program's own words, for those who want to know. */
  readonly detail: string;

  constructor(kind: ErrorKind, detail = '') {
    super(FRIENDLY[kind]);
    this.name = 'ModelError';
    this.kind = kind;
    this.detail = detail.slice(0, 400);
  }
}
