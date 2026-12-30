#!/usr/bin/env bash
# Gets the typeface of Glyphs, Instrument Sans (SIL Open Font License 1.1), as one file that can be thick and thin.
set -e
cd "$(dirname "$0")/panel"
from=https://raw.githubusercontent.com/google/fonts/830874326c27dfb33a81dc98b5476bd05a961fe6/ofl/instrumentsans
test -f font.ttf || curl -fsSL -o font.ttf "$from/InstrumentSans%5Bwdth,wght%5D.ttf"
test -f OFL.txt || curl -fsSL -o OFL.txt "$from/OFL.txt"
sha256sum font.ttf
