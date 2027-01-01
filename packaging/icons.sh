#!/usr/bin/env bash
# SPDX-License-Identifier: AGPL-3.0-only
# Draws the icons of the program out of icon.svg. Needs rsvg-convert and ImageMagick.
set -euo pipefail
cd "$(dirname "$0")/../app/src-tauri/icons"

draw() { rsvg-convert --width "$1" --height "$1" icon.svg --output "$2"; }
draw 32 32x32.png
draw 128 128x128.png
draw 256 128x128@2x.png
draw 512 icon.png

# Windows takes the size that it needs out of one file.
parts=$(mktemp -d)
trap 'rm -r "$parts"' EXIT
files=()
for size in 16 24 32 48 256; do
    draw "$size" "$parts/$size.png"
    files+=("$parts/$size.png")
done
# The large one is kept as a PNG, or the file would be ten times as big.
magick "${files[@]}" -define icon:png-compression-size=256 icon.ico
