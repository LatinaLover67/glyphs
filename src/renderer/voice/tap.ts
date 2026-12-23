/** Runs beside the page, on the sound thread, and hands over every sample in pieces of 32 ms. */
declare class AudioWorkletProcessor { readonly port: MessagePort }
declare function registerProcessor(name: string, processor: new () => AudioWorkletProcessor): void;

const FRAME = 512;

registerProcessor('tap', class extends AudioWorkletProcessor {
  private piece = new Float32Array(FRAME);
  private n = 0;

  process([input]: Float32Array[][]): boolean {
    const sound = input?.[0];
    if (!sound) return true;
    for (const v of sound) {
      this.piece[this.n++] = v;
      if (this.n < FRAME) continue;
      this.port.postMessage(this.piece, [this.piece.buffer]);
      this.piece = new Float32Array(FRAME);
      this.n = 0;
    }
    return true;
  }
});
