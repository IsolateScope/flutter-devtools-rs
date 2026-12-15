#!/usr/bin/env bash
# Package an fdt.app bundle into a compressed (UDZO) DMG with an Applications drop link. The volume is
# named "fdt <version>", with the version read from the bundle. Pass --sign to sign the DMG itself
# (needed before notarizing it).
#
#   scripts/dmg-macos.sh target/release/bundle/fdt.app fdt-1.2.3-macos-universal.dmg
#   scripts/dmg-macos.sh <app> <out.dmg> --sign "Developer ID Application: Name (TEAMID)"
set -euo pipefail

usage="usage: scripts/dmg-macos.sh <app> <out.dmg> [--sign <identity>]"
[ $# -ge 2 ] || { echo "$usage" >&2; exit 2; }
app=$1
out=$2
shift 2
identity=""
while [ $# -gt 0 ]; do
  case "$1" in
    --sign)
      [ $# -ge 2 ] && [ -n "$2" ] || { echo "$usage" >&2; exit 2; }
      identity=$2
      shift
      ;;
    *) echo "$usage" >&2; exit 2 ;;
  esac
  shift
done

[ "$(uname -s)" = Darwin ] || { echo "dmg-macos.sh only runs on macOS" >&2; exit 1; }
[ -d "$app" ] || { echo "app bundle not found: $app" >&2; exit 1; }

version=$(plutil -extract CFBundleShortVersionString raw "$app/Contents/Info.plist")
[ -n "$version" ] || { echo "no CFBundleShortVersionString in $app/Contents/Info.plist" >&2; exit 1; }

stage=$(mktemp -d)
trap 'rm -rf "$stage"' EXIT
ditto "$app" "$stage/fdt.app"
ln -s /Applications "$stage/Applications"

mkdir -p "$(dirname "$out")"
rm -f "$out"
hdiutil create -quiet -volname "fdt $version" -srcfolder "$stage" -format UDZO -ov "$out"

if [ -n "$identity" ]; then
  codesign --force --timestamp --sign "$identity" "$out"
  codesign --verify --strict "$out"
fi
echo "built $out (volume 'fdt $version')"
