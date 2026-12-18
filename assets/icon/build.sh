#!/usr/bin/env bash
# Render the icon SVGs into platform files. Needs rsvg-convert and ImageMagick (brew install librsvg
# imagemagick); the macOS .icns also needs iconutil, which ships with macOS.
#   assets/icon/build.sh
set -euo pipefail
cd "$(dirname "$0")"
python3 generate.py >/dev/null

render() { rsvg-convert -w "$3" -h "$3" "$1" -o "$2"; }
# Sizes up to 32 px use the simplified artwork.
pick() { if [ "$2" -le 32 ]; then echo "$1-small.svg"; else echo "$1.svg"; fi; }

rm -rf macos windows linux && mkdir -p macos windows linux
render traceflare-icon.svg traceflare-icon-1024.png 1024

# macOS .icns
iconset=$(mktemp -d)/traceflare.iconset && mkdir "$iconset"
for s in 16 32 128 256 512; do
  render "$(pick traceflare-icon $s)" "$iconset/icon_${s}x${s}.png" $s
  render "$(pick traceflare-icon $((s * 2)))" "$iconset/icon_${s}x${s}@2x.png" $((s * 2))
done
iconutil -c icns "$iconset" -o macos/traceflare.icns
rm -rf "$(dirname "$iconset")"

# Windows .ico
tmp=$(mktemp -d)
for s in 16 24 32 48 64 128 256; do render "$(pick traceflare-icon-flat $s)" "$tmp/$s.png" $s; done
magick "$tmp"/{16,24,32,48,64,128,256}.png windows/traceflare.ico
rm -rf "$tmp"

# Linux: hicolor PNGs plus the scalable SVG
for s in 16 24 32 48 64 128 256 512; do render "$(pick traceflare-icon-flat $s)" "linux/traceflare-$s.png" $s; done
cp traceflare-icon-flat.svg linux/traceflare.svg

echo "built macos/traceflare.icns, windows/traceflare.ico, linux/ and traceflare-icon-1024.png"
