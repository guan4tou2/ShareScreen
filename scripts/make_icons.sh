#!/usr/bin/env bash
# Regenerates every app icon from assets/brand. Needs rsvg-convert, ImageMagick and iconutil.
# The outputs are committed, so builds do not need these tools.
set -euo pipefail
cd "$(dirname "$0")/.."
work="$(mktemp -d "${TMPDIR:-/tmp}/sharescreen-icons.XXXXXX")"
trap 'rm -rf "$work"' EXIT

# Windows: the mark on a transparent background, every size Explorer and the taskbar ask for.
sizes=(16 20 24 32 40 48 64 96 256)
for s in "${sizes[@]}"; do rsvg-convert -w "$s" -h "$s" assets/brand/sharescreen-mark.svg -o "$work/w$s.png"; done
magick $(for s in "${sizes[@]}"; do echo "$work/w$s.png"; done) crates/sharescreen-windows/native/app.ico

# Mac: the mark on the standard app tile.
set_dir="$work/AppIcon.iconset"
mkdir "$set_dir"
for s in 16 32 128 256 512; do
  rsvg-convert -w "$s" -h "$s" assets/brand/sharescreen-app-mac.svg -o "$set_dir/icon_${s}x${s}.png"
  rsvg-convert -w $((s * 2)) -h $((s * 2)) assets/brand/sharescreen-app-mac.svg -o "$set_dir/icon_${s}x${s}@2x.png"
done
iconutil -c icns "$set_dir" -o apps/macos/Resources/AppIcon.icns
echo "app.ico: $(magick identify crates/sharescreen-windows/native/app.ico | wc -l | tr -d ' ') sizes; AppIcon.icns: $(wc -c < apps/macos/Resources/AppIcon.icns) bytes"
