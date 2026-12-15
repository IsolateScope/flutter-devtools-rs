#!/usr/bin/env bash
# Package a Linux fdt binary as fdt-<version>-linux-x86_64.tar.gz.
# Usage: scripts/package-linux.sh <binary> <version> <out-dir>
set -euo pipefail

if [ "$#" -ne 3 ]; then
  echo "usage: $0 <binary> <version> <out-dir>" >&2
  exit 2
fi
binary=$1
version=$2
out_dir=$3

if [ ! -f "$binary" ]; then
  echo "error: binary not found: $binary" >&2
  exit 1
fi

root=$(cd "$(dirname "$0")/.." && pwd)
name="fdt-$version-linux-x86_64"

stage=$(mktemp -d)
trap 'rm -rf "$stage"' EXIT
pkg="$stage/$name"

mkdir -p "$pkg/bin" "$pkg/share/applications"
cp "$binary" "$pkg/bin/fdt"
cp "$root/packaging/linux/fdt.desktop" "$pkg/share/applications/fdt.desktop"
cp "$root/LICENSE" "$pkg/LICENSE"
cp "$root/packaging/linux/README.txt" "$pkg/README.txt"
for size in 16 24 32 48 64 128 256 512; do
  dir="$pkg/share/icons/hicolor/${size}x${size}/apps"
  mkdir -p "$dir"
  cp "$root/assets/icon/linux/fdt-$size.png" "$dir/fdt.png"
done

# Set modes explicitly so the archive does not depend on the umask.
find "$pkg" -type d -exec chmod 755 {} +
find "$pkg" -type f -exec chmod 644 {} +
chmod 755 "$pkg/bin/fdt"

mkdir -p "$out_dir"
out_dir=$(cd "$out_dir" && pwd)
tar -czf "$out_dir/$name.tar.gz" -C "$stage" "$name"
echo "$out_dir/$name.tar.gz"
