#!/usr/bin/env bash
# Package an TraceFlare.app bundle into a compressed (UDZO) DMG with an Applications drop link. The volume is
# named "TraceFlare <version>", with the version read from the bundle. Pass --sign to sign the DMG itself
# (needed before notarizing it).
#
#   scripts/dmg-macos.sh target/release/bundle/TraceFlare.app traceflare-1.2.3-macos-universal.dmg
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
ditto "$app" "$stage/TraceFlare.app"
ln -s /Applications "$stage/Applications"

mkdir -p "$(dirname "$out")"
rm -f "$out"
# hdiutil create sometimes fails with "Resource busy" on hosted runners, so retry a few times.
attempt=1
until hdiutil create -quiet -volname "TraceFlare $version" -srcfolder "$stage" -format UDZO -ov "$out"; do
  if [ "$attempt" -ge 3 ]; then
    echo "hdiutil create failed after $attempt attempts" >&2
    exit 1
  fi
  echo "hdiutil create failed (attempt $attempt of 3); retrying in 5 seconds" >&2
  attempt=$((attempt + 1))
  sleep 5
done

if [ -n "$identity" ]; then
  codesign --force --timestamp --sign "$identity" "$out"
  codesign --verify --strict "$out"
fi
echo "built $out (volume 'TraceFlare $version')"
