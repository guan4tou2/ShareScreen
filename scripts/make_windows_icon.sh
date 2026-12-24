#!/usr/bin/env bash
# Regenerates the Windows icon from its SVG source. Needs rsvg-convert and ImageMagick.
set -euo pipefail
cd "$(dirname "$0")/../crates/sharescreen-windows/native"
work="$(mktemp -d)"
trap 'rm -rf "$work"' EXIT
sizes=(16 20 24 32 40 48 64 96 256)
for s in "${sizes[@]}"; do rsvg-convert -w "$s" -h "$s" app_icon.svg -o "$work/$s.png"; done
magick $(for s in "${sizes[@]}"; do echo "$work/$s.png"; done) app.ico
magick identify app.ico | awk '{print $3}' | tr '\n' ' '; echo
