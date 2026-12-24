import { BEFORE, volume } from './ear.ts';

/**
 * One open microphone. It notices two things nobody tells it: that no sound arrives
 * anymore, as after the computer has slept, and that only perfect silence arrives, as
 * from a wireless headset that is switched off.
 */
export interface Line {
  label: string;
  /** Tells which device it is, also when it was opened as "the usual one". */
  device: string;
  /** The last third of a second. */
  readonly recent: Float32Array[];
  /** When the last piece of sound came, and the last one that was not perfectly silent. */
  readonly cameAt: number;
  readonly soundAt: number;
  hear: (frame: Float32Array) => void;
  onEnd: () => void;
  /** Done with the first sound. */
  arrives: Promise<void>;
  close: () => void;
}

/** A real microphone is never as quiet as this, not even in an empty room. */
export const NOTHING = 1e-5;
/** What the computer plays is not what somebody says, and opening a Bluetooth microphone would spoil the music in it. */
const NOT_A_SPARE = /stereo ?mix|what u hear|wave ?out|loopback|virtual|vb-audio|cable (?:out|in)put|streaming microphone|bluetooth|hands-?free/i;

const ask = (id: string, noise: boolean): Promise<MediaStream> => navigator.mediaDevices.getUserMedia({
  // There is no echo to take out: it falls silent before it listens.
  audio: { echoCancellation: false, noiseSuppression: noise, autoGainControl: true, channelCount: 1, ...(id && { deviceId: { exact: id } }) },
});

/** The chosen one, or if it is not plugged in, any other: that is better than none. */
async function microphone(id: string, noise: boolean): Promise<MediaStream> {
  try {
    return await ask(id, noise);
  } catch (err) {
    if (id && /Overconstrained|NotFound/.test((err as Error).name)) return ask('', noise);
    throw err;
  }
}

export async function openLine(c: AudioContext, id: string, noise: boolean): Promise<Line> {
  const stream = await microphone(id, noise), track = stream.getAudioTracks()[0]!;
  const source = c.createMediaStreamSource(stream), tap = new AudioWorkletNode(c, 'tap');
  const recent: Float32Array[] = [];
  let cameAt = performance.now(), soundAt = cameAt;
  const line: Line = {
    label: track.label.replace(/^(Default|Communications) - /, ''), device: track.getSettings().groupId ?? track.label, recent,
    get cameAt() { return cameAt; },
    get soundAt() { return soundAt; },
    hear: () => {}, onEnd: () => {},
    arrives: new Promise<void>((resolve, reject) => {
      const timer = setTimeout(() => reject(new Error('It gives no sound.')), 5000);
      tap.port.onmessage = ({ data }: MessageEvent<Float32Array>) => {
        clearTimeout(timer);
        cameAt = performance.now();
        if (volume(data) > NOTHING) soundAt = cameAt;
        recent.push(data);
        if (recent.length > BEFORE) recent.shift();
        resolve();
        line.hear(data);
      };
      source.connect(tap).connect(c.destination);
    }),
    close: () => {
      line.hear = line.onEnd = () => {};
      tap.port.onmessage = null;
      source.disconnect();
      tap.disconnect();
      // This also puts out the system's microphone sign.
      for (const t of stream.getTracks()) t.stop();
    },
  };
  line.arrives.catch(() => {});
  track.addEventListener('ended', () => line.onEnd());
  return line;
}

const inputs = async (): Promise<MediaDeviceInfo[]> => (await navigator.mediaDevices.enumerateDevices()).filter((d) => d.kind === 'audioinput');

/** Changes when a microphone comes or goes, or another one becomes the usual one. */
export const inputsNow = async (): Promise<string> => (await inputs()).map((d) => `${d.deviceId} ${d.label} ${d.groupId}`).join('\n');

/** The other microphones that could stand in for one that gives nothing, the usual one first. */
export async function spares(besides: string[]): Promise<string[]> {
  const all = await inputs(), usual = all.find((d) => d.deviceId === 'default')?.groupId;
  return all.filter((d) => d.deviceId && !['default', 'communications'].includes(d.deviceId) && !besides.includes(d.groupId) && !NOT_A_SPARE.test(d.label))
    .sort((a, b) => Number(b.groupId === usual) - Number(a.groupId === usual)).map((d) => d.deviceId);
}
