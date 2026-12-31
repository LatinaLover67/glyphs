#!/usr/bin/env bash
# Puts the pictures that test/e2e/whole.mjs has taken into one, looks.jpg.
im=$(command -v magick || command -v convert); cd test/e2e/output || exit 0; rm -f all-*.png
n=0; for f in panel-first-run.png panel-approval.png panel-files.png light-panel-approval.png settings-model.png settings-voice.png settings-privacy.png light-settings.png what-the-model-sees.jpg desktop-teaching.jpg failed-*.jpg; do
  [ -s "$f" ] && [ $n -lt 12 ] || continue; n=$((n + 1))
  $im "$f" -background '#7d93ad' -flatten -resize 480x420 -gravity center -extent 484x424 "all-$(printf %02d $n).png"
done
[ $n -gt 0 ] || exit 0
montage all-*.png -tile 4x -geometry +2+2 -background '#7d93ad' ../../../looks.jpg 2> /dev/null || $im montage all-*.png ../../../looks.jpg; rm -f all-*.png; exit 0
