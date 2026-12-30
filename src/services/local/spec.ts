import { availableParallelism } from 'node:os';

/** A file from somewhere else. It is only ever used when it is exactly this one. */
export interface RemoteFile {
  name: string;
  url: string;
  size: number;
  /** In hex, or the way npm gives it: "sha512-" and base64. */
  sha256: string;
}

export interface ModelFiles {
  speech: RemoteFile;
  ears: RemoteFile;
  runner: RemoteFile | undefined;
  /** What did the same in earlier versions. It goes on working until the new ones are here. */
  before?: { speech: RemoteFile; ears: RemoteFile };
}

const HUB = 'https://huggingface.co/ggml-org';
const COHERE = `${HUB}/cohere-transcribe-2.0-nano-GGUF/resolve/b136349f147af4160b079e667e00601eda37a4a8`;
/** Our own, because nobody else had it: the same file as above in a quarter of the bits. */
const SMALLER = 'https://github.com/LatinaLover67/glyphs/releases/download/speech-1';
const file = (at: string, name: string, size: number, sha256: string): RemoteFile => ({ name, url: `${at}/${name}`, size, sha256 });

const BUILD = 'b13590';
const RELEASE = `https://github.com/ggml-org/llama.cpp/releases/download/${BUILD}`;

/** llama.cpp (MIT) runs the model. */
const RUNNERS: Record<string, RemoteFile> = {
  'win32-x64': file(RELEASE, `llama-${BUILD}-bin-win-vulkan-x64.zip`, 31_131_519, '9e1bf188ad916d7968794ff4db9ff5e980a570c6f80bdcb327534c23945c96bd'),
  'win32-arm64': file(RELEASE, `llama-${BUILD}-bin-win-vulkan-arm64.zip`, 20_256_503, '0821915e924373c7a7dfb2dc5eb476b4ce0b5ce5106f9d73298027383cb26882'),
  'linux-x64': file(RELEASE, `llama-${BUILD}-bin-ubuntu-x64.tar.gz`, 24_794_697, 'cf51fc734d822337fd0c0518466a8f3fbdb6e3fb5be6f23d33a117b42bb72c93'),
  'linux-arm64': file(RELEASE, `llama-${BUILD}-bin-ubuntu-arm64.tar.gz`, 20_220_844, 'b8a4ed6d7401664dede52d1d3b028e242801a6d16e3414c54ab6524dbc045fbe'),
  'darwin-arm64': file(RELEASE, `llama-${BUILD}-bin-macos-arm64.tar.gz`, 17_894_984, '9810bfdd8289ab0c82d3f80668d4752e41359c024182748bc872c064f3e7688c'),
};

/** Everything that is downloaded, converted by the makers of llama.cpp and pinned to one version. */
export const filesFor = (platform: string, arch: string): ModelFiles => ({
  // Cohere Transcribe 2.0 Nano, 450 million parameters, writes down speech in 14 languages (Apache 2.0).
  // With 4 bits for a number it takes up about half as much as with 8, and hears just as well.
  speech: file(COHERE, 'cohere-transcribe-2.0-nano-Q4_K_M.gguf', 54_379_904, '06cc8df4a3f2d942a55f90120b2091003933d8d79f5a5daa4e1b77edc3691161'),
  ears: file(SMALLER, 'mmproj-cohere-transcribe-2.0-nano-Q4_0.gguf', 204_544_576, 'ab4b1a7466cb931c197199519fe76188c2462959cbf2498510d7876a2659ca0a'),
  runner: RUNNERS[`${platform}-${arch}`],
  // Until 0.22.
  before: {
    speech: file(COHERE, 'cohere-transcribe-2.0-nano-Q8_0.gguf', 89_564_544, 'f74c2d3aad7fd4d21a35d4f073c52f773174f23f08e45714310defbc5ca711b7'),
    ears: file(COHERE, 'mmproj-cohere-transcribe-2.0-nano-Q8_0.gguf', 383_457_888, '8d63b09ac86cea21f190e35a3e7dabd0a1357499590fa9c7984c6e72c51ef90c'),
  },
});

const KOKORO = `${HUB}/Kokoro-82M-GGUF/resolve/ed4a98eab16351c7d803ff011e88267a5b036666`;

/** Kokoro, 82 million parameters, speaks English with many voices (Apache 2.0). First the model, then what turns its thoughts into sound. */
export const VOICE_FILES: RemoteFile[] = [
  file(KOKORO, 'Kokoro-82M-F32.gguf', 61_774_240, 'be19298184f1a2577eb20e4689f1e2b315cbf474c39e113f192991fef3c85c6e'),
  file(KOKORO, 'mmproj-Kokoro-82M-F16.gguf', 208_456_512, '071d20f53b7c5d64b08a24bff5dfb77c2ea0df843a7c6c2356998a735ec6929d'),
];

/** On the processor, too, and on all of it: these are short moments, and somebody waits for the words. The graphics card would need seconds to get ready for every new length of a sentence. */
export const SPEAKING_ARGS = ['--threads', String(availableParallelism()), '--parallel', '1', '--cache-ram', '0', '--no-ui', '--n-gpu-layers', '0', '--no-mmproj-offload', '--device', 'none'];

/** On the processor: it is quick enough there, and the graphics card is left to the user's games. */
export const HEARING_ARGS = [
  '--parallel', '1', '--cache-ram', '0', '--no-ui',
  // Should Glyphs ever crash, the memory is freed all the same.
  '--sleep-idle-seconds', '900',
  '--ctx-size', '2048', '--n-gpu-layers', '0', '--no-mmproj-offload', '--device', 'none',
  // A second copy of it in another order helps ARM chips. On the others it only takes up memory.
  ...(process.arch === 'x64' ? ['--no-repack'] : []),
];
