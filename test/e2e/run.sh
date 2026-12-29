#!/usr/bin/env bash
# Builds the app and runs the end-to-end test on macOS or Linux, with X11 or in a session of test/ci/wayland.sh. The same as run.ps1 on Windows.
# It covers the primary screen for about a minute. Leave the mouse and keyboard alone.
set -eu
cd "$(dirname "$0")/../.."
out=test/e2e/output
mkdir -p "$out"
node scripts/build.mjs --e2e > /dev/null
said='Please click the magenta square on the right hand side.'
if [ "$(uname)" = Darwin ]; then
  swiftc -O -o "$out/bench" test/e2e/target.swift
  electron=node_modules/electron/dist/Electron.app/Contents/MacOS/Electron
  if [ -z "${NO_VOICE:-}" ]; then
    say -o "$out/voice.wav" --file-format=WAVE --data-format=LEI16@48000 "[[slnc 2000]] $said [[slnc 8000]]"
    export E2E_VOICE_FILE="$PWD/$out/voice.wav"
  fi
  "$electron" dist/e2e.cjs
else
  electron=node_modules/electron/dist/electron
  if [ -z "${NO_VOICE:-}" ] && command -v espeak-ng > /dev/null; then
    espeak-ng -m -w "$out/voice.wav" "<speak><break time=\"2s\"/>$said<break time=\"8s\"/></speak>"
    export E2E_VOICE_FILE="$PWD/$out/voice.wav"
  fi
  "$electron" --ozone-platform=x11 dist/e2e.cjs
fi
