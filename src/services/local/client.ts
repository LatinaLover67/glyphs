import { ModelError } from './errors.ts';

export interface ClientOptions {
  /** Address of the program that runs the model, always on this computer. */
  baseUrl: string;
  key: string;
  fetch?: typeof fetch;
  timeoutMs?: number;
}

/** Talks to llama.cpp's server on this computer. */
export class ModelClient {
  private readonly o: Required<ClientOptions>;

  constructor(o: ClientOptions) {
    this.o = { fetch: globalThis.fetch.bind(globalThis), timeoutMs: 120_000, ...o };
  }

  /** Writes down what is said in a 16 kHz recording. An empty language is detected. */
  async transcribe(wav: Uint8Array, language: string, signal?: AbortSignal): Promise<string> {
    const form = new FormData();
    form.append('file', new Blob([new Uint8Array(wav)], { type: 'audio/wav' }), 'speech.wav');
    form.append('response_format', 'json');
    if (language) form.append('language', language);
    const late = AbortSignal.timeout(this.o.timeoutMs);
    try {
      const res = await this.o.fetch(`${this.o.baseUrl}/audio/transcriptions`, {
        method: 'POST', headers: { Authorization: `Bearer ${this.o.key}` }, body: form, signal: signal ? AbortSignal.any([signal, late]) : late,
      });
      const said = (await res.json().catch(() => null)) as { text?: string; error?: { message?: string } } | null;
      if (signal?.aborted) throw new ModelError('aborted');
      if (!res.ok) throw new ModelError(res.status >= 500 ? 'stopped' : 'rejected', said?.error?.message || `HTTP ${res.status}`);
      return (said?.text ?? '').replace(/\s+/g, ' ').trim();
    } catch (err) {
      if (signal?.aborted) throw new ModelError('aborted');
      if (late.aborted) throw new ModelError('timeout');
      throw err instanceof ModelError ? err : new ModelError('stopped', (err as Error).message);
    }
  }

  /** Speaks a text. The answer is 16-bit sound at 24 kHz. */
  async speak(text: string, o: { voice: string; speed: number }, signal?: AbortSignal): Promise<Uint8Array> {
    const late = AbortSignal.timeout(this.o.timeoutMs);
    try {
      const res = await this.o.fetch(this.o.baseUrl.replace(/\/v1$/, '/tts'), {
        method: 'POST', headers: { Authorization: `Bearer ${this.o.key}`, 'Content-Type': 'application/json' },
        body: JSON.stringify({ input: text, voice: o.voice, speed: o.speed, response_format: 'pcm16' }), signal: signal ? AbortSignal.any([signal, late]) : late,
      });
      if (!res.ok) throw new ModelError(res.status >= 500 ? 'stopped' : 'rejected', `HTTP ${res.status}`);
      return new Uint8Array(await res.arrayBuffer());
    } catch (err) {
      if (signal?.aborted) throw new ModelError('aborted');
      if (late.aborted) throw new ModelError('timeout');
      throw err instanceof ModelError ? err : new ModelError('stopped', (err as Error).message);
    }
  }
}
