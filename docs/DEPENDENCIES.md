# Dependencies

Everything Glyphs takes from outside. Versions are pinned in `package.json`.

## Shipped in the app

| Package | Version | Licence | Why |
|---|---|---|---|
| Electron | 45.8.2 | MIT | Windows, screen capture, tray. Includes Chromium and Node |
| koffi | 3.5.1 | MIT | Calls the system's own mouse, keyboard, window and accessibility functions from TypeScript, so there is no C++ to compile |
| React, React DOM | 19.3.1 | MIT | Panel and settings |
| zod | 4.6.7 | MIT | Checks settings and everything a model sends before it is used |
| Instrument Sans | 5.3.1 | OFL-1.1 | The typeface, bundled so nothing loads from the web |
| cosmic-text, tiny-skia, kurbo | 0.19.0, 0.12.0, 0.13.2 | MIT or Apache-2.0, BSD-3-Clause | The panel in Rust (Windows) and the installer for Linux: letters, shapes, curves |
| zune-jpeg, serde | 0.5.19, 1 | MIT, Apache-2.0 or Zlib | The same: small pictures of files, messages of the app |
| windows (for Rust) | 0.101.0 | MIT or Apache-2.0 | The same: windows, glass, keyboard and files |

The packaged app lists these licences in `resources\THIRD-PARTY-LICENSES.txt`. Electron's and Chromium's own licences sit next to `Glyphs.exe`.

## Downloaded when you press Connect

| File | Size | Licence | From |
|---|---|---|---|
| Claude Code 2.1.356 | 169 MB, 328 MB unpacked | Anthropic's own terms, not open source | registry.npmjs.org, published by Anthropic |

It is pinned to one version and its SHA-512 fingerprint in `src/services/claude/spec.ts`, used unchanged, and does not update itself. On Windows it is kept in `%LOCALAPPDATA%\Glyphs\claude`. It is not part of the packaged app.

## Downloaded when you press Download voice

Each file is pinned to one version and one SHA-256 fingerprint in `src/services/local/spec.ts`. On Windows they are kept in `%LOCALAPPDATA%\Glyphs\models`.

| File | Size | Licence | From |
|---|---|---|---|
| Cohere Transcribe 2.0 Nano, 4-bit (`cohere-transcribe-2.0-nano-Q4_K_M.gguf`) | 54 MB | Apache-2.0 | Cohere, converted by ggml-org, huggingface.co |
| Its sound reader (`mmproj-cohere-transcribe-2.0-nano-Q4_0.gguf`) | 205 MB | Apache-2.0 | Cohere, made smaller at GitHub by `scripts/speech`, in the release `speech-1` of this repository |
| Kokoro 82M (`Kokoro-82M-F32.gguf`), by itself after the others, if answers are spoken | 62 MB | Apache-2.0 | hexgrad, converted by ggml-org, huggingface.co |
| What turns it into sound (`mmproj-Kokoro-82M-F16.gguf`) | 208 MB | Apache-2.0 | Same |
| llama.cpp b13590, Vulkan build | 31 MB | MIT | github.com/ggml-org/llama.cpp |

## Used only to build

| Package | Version | Licence | Why |
|---|---|---|---|
| esbuild | 0.28.2 | MIT | Bundles the code |
| TypeScript | 7.1.2 | Apache-2.0 | Type checking |
| @electron/packager | 20.3.1 | BSD-2-Clause | Makes the standalone app |
| @electron/fuses | 2.1.3 | MIT | Switches off Electron features the finished app must not expose |
| resedit | 2.0.3 | MIT | Gives the panel's program its name and picture |
| @electron/universal | 3.0.6 | MIT | Makes one app for every Mac out of the two for each kind of chip |
| Rust | the one at GitHub | MIT or Apache-2.0 | Builds the panel's program. Every part of it is pinned in `rust/panel/Cargo.lock` |
| Type packages for Node, React | see `package.json` | MIT | Type checking |
| Node.js | 26.15.1 | MIT | Runs the build. Portable copy from nodejs.org in `.tools\node`, checked against the published SHA-256. Not needed to run the app |

## Services

| Service | Needed for | Credential |
|---|---|---|
| Claude plan (Pro or higher) | Thinking. Without it, Glyphs only opens things and learns phrases | You sign in on Anthropic's page. No key. Counts towards the plan's limit |
| Apple Developer account | Signing for macOS. Without it, macOS asks for permissions again after each build | Paid, optional |
| Code signing by [SignPath Foundation](https://signpath.org) | A known publisher, and in time no more SmartScreen warning | Free for open source, if they accept the project. See [SIGNING.md](SIGNING.md) |

Writing down speech needs no service. There is no server of our own, no analytics, and no crash reporting. New versions come from the releases of a GitHub repository, which is asked for `latest.json` at each start, every ten minutes, and when the panel opens. Nothing about you or your computer is sent with it, but GitHub sees your IP address, as with any page.

## Added to the downloads for Linux

| File | Version | Licence | Why |
|---|---|---|---|
| AppImage runtime (`runtime-x86_64`, `runtime-aarch64`) | 20251108 | MIT, with parts under others | The beginning of the `.AppImage` that opens the rest of it. Pinned by its SHA-256 in `scripts/pack.mjs`, from github.com/AppImage/type2-runtime |
| winit, softbuffer | 0.30.13, 0.4.8 | Apache-2.0, MIT or Apache-2.0 | The window of the installer for Linux, on Wayland and X11 |
| ureq, with rustls | 3.5.2 | MIT or Apache-2.0 | Its download, over HTTPS |

`sh Glyphs-linux.run --licenses` shows the licences of everything in the installer.

## System functions

**Windows:** SendInput, low-level mouse and keyboard hooks, UI Automation, window listing, Windows.UI.Composition for the glass (Windows 11).

**macOS:** CGEvent, event taps, AXUIElement, CGWindowList. Needs the Screen Recording, Accessibility, Input Monitoring and Microphone permissions, which only you can grant.

**Linux:** XTEST, XInput2, EWMH, and GIO for AT-SPI over D-Bus. With Wayland instead: the desktop's own protocols (virtual pointer and keyboard, screencopy, idle notification, list of windows), or the portals RemoteDesktop, ScreenCast and GlobalShortcuts with PipeWire. All of them come with the desktop. The panel itself is shown through XWayland. `pactl` for the volume and `pkexec` for updating a package.
