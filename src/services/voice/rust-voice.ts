import { RustPart } from '../native/rust.ts';
import type { Clip, VoiceCalls, VoiceEvent } from './service.ts';

export interface Input { id: string; name: string }
type Written<T> = { [K in keyof T]: T[K] extends Uint8Array | null ? string | null : T[K] };

const bytes = (s: string): Uint8Array => Buffer.from(s, 'base64');
/** These say something about the microphone, not about the part that opens it. A page could do no better. */
const KNOWN = /^(?:NotAllowed|NotFound|NotReadable|Abort)Error|gives no sound|was closed|not open/;

export interface RustVoiceOptions {
  path: string | string[];
  /** A sound file instead of the microphone. Only tests have one. */
  file?: string;
  onEvent: (e: VoiceEvent) => void;
  onGone: () => void;
  /** The microphone the user chose. */
  chosen: (id: string) => Promise<string>;
  /** The hidden page, when it does not work here. */
  page: () => Promise<VoiceCalls>;
}

/** The microphone and the loudspeaker on Windows (rust/panel/src/hear.rs and say.rs). */
export class RustVoice implements VoiceCalls {
  private readonly part: RustPart;
  private readonly o: RustVoiceOptions;

  constructor(o: RustVoiceOptions) {
    this.o = o;
    this.part = new RustPart(o.path, { args: o.file ? ['hear', o.file] : ['hear'], onGone: o.onGone, onEvent: (e) => o.onEvent(this.read(e as Written<VoiceEvent>)) });
  }

  get works(): boolean {
    return !this.part.broken;
  }

  private read(e: Written<VoiceEvent>): VoiceEvent {
    const all: Record<string, unknown> = { ...e };
    for (const k of ['wav', 'head', 'all']) if (typeof all[k] === 'string') all[k] = bytes(all[k]);
    return all as unknown as VoiceEvent;
  }

  /** What only this part cannot do, the page may still be able to. */
  private async opens<T>(t: 'start' | 'attend', o: { deviceId: string; noise: boolean }): Promise<T> {
    try {
      return await this.part.ask<T>(t, { ...o, deviceId: await this.o.chosen(o.deviceId) });
    } catch (err) {
      const { message } = err as Error;
      if (KNOWN.test(message)) throw err;
      this.part.giveUp(message);
      return (await this.o.page())[t](o as never) as Promise<T>;
    }
  }

  prepare: VoiceCalls['prepare'] = () => this.part.open();
  start: VoiceCalls['start'] = (o) => this.opens<void>('start', o);
  attend: VoiceCalls['attend'] = (o) => this.opens<boolean>('attend', o);
  finish: VoiceCalls['finish'] = async () => {
    const clip = await this.part.ask<Written<Clip>>('finish');
    return { ...clip, wav: bytes(clip.wav!) } as Clip;
  };
  cancel: VoiceCalls['cancel'] = () => this.part.ask('cancel');
  ignore: VoiceCalls['ignore'] = () => this.part.ask('ignore');
  meter: VoiceCalls['meter'] = (o) => this.part.ask('meter', o);
  speak: VoiceCalls['speak'] = (o) => this.part.ask('speak', o);
  play: VoiceCalls['play'] = ({ id, pcm, last, rings }) => this.part.ask('play', { n: id, pcm: pcm && Buffer.from(pcm.buffer, pcm.byteOffset, pcm.byteLength).toString('base64'), last, rings });
  hush: VoiceCalls['hush'] = () => this.part.ask('hush');
  inputs = (): Promise<Input[]> => this.part.ask<Input[]>('inputs');

  dispose(): void {
    this.part.end();
  }
}
