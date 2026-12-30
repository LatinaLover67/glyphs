#!/usr/bin/env bash
# Lets one model write down everything: one.sh "<speech> <ears>" or "tiny", then linux or windows
set -e
export PYTHONIOENCODING=utf8
if [ "$1" = tiny ]; then
  if [ ! -d tinyasr ]; then
    git init -q tinyasr && cd tinyasr && git remote add origin https://github.com/dkaraush/tinyasr && git sparse-checkout set --no-cone '/src/' '/Cargo.toml' '/include/' && git fetch -q --depth 1 --filter=blob:none origin "$TINY_CODE" && git checkout -q FETCH_HEAD && cd ..
    (cd test/ci/speech/tiny && cargo build -q --release)
    for f in silero_vad.onnx en-es-it-pt.tzf en-ru-uk.tzf fr-de.tzf; do curl -fsSL "$HUB/TelegramMessenger/TinyASR/resolve/$TINY/models/$f.gz" | gzip -d > "$f"; done
  fi
  T=$(ls test/ci/speech/tiny/target/release/tiny test/ci/speech/tiny/target/release/tiny.exe 2>/dev/null | head -1)
  python test/ci/speech/hear.py 'tiny(en,es,it,pt)' clips tiny "$T" silero_vad.onnx en-es-it-pt.tzf fr-de.tzf
  python test/ci/speech/hear.py 'tiny(en,ru,uk)' clips tiny "$T" silero_vad.onnx en-ru-uk.tzf en-es-it-pt.tzf fr-de.tzf
else
  read -r speech ears <<< "$1"
  if [ ! -d bin ]; then
    mkdir bin
    if [ "$2" = windows ]; then
      curl -fsSL -o bin.zip "https://github.com/ggml-org/llama.cpp/releases/download/$LLAMA/llama-$LLAMA-bin-win-vulkan-x64.zip" && /c/Windows/System32/tar.exe -xf bin.zip -C bin
    else curl -fsSL "https://github.com/ggml-org/llama.cpp/releases/download/$LLAMA/llama-$LLAMA-bin-ubuntu-x64.tar.gz" | tar xz -C bin; fi
  fi
  S=$(find bin -name llama-server -o -name llama-server.exe | head -1)
  LD_LIBRARY_PATH=$(dirname "$S") python test/ci/speech/hear.py "$speech+$ears" clips server "$S" "models/$speech.gguf" "models/ears-$ears.gguf"
fi
