#!/usr/bin/env bash
# Build IsolateScope.app: a release build wrapped in an app bundle with the icon. By default it targets this
# Mac and is signed ad hoc so it runs locally (daily use on the author's machine). The release
# pipeline (DMG, notarization; see docs/releasing.md) uses the flags below.
#
#   scripts/bundle-macos.sh                    # builds target/release/bundle/IsolateScope.app
#   scripts/bundle-macos.sh --install          # ...and copies it to /Applications (replacing an older copy)
#   scripts/bundle-macos.sh --universal        # arm64 + x86_64 binary (macOS 11.0 minimum) instead of host-only
#   scripts/bundle-macos.sh --sign <identity>  # sign with a Developer ID identity (hardened runtime, secure
#                                              # timestamp) instead of ad hoc; "-" is ad hoc with those options
set -euo pipefail
cd "$(dirname "$0")/.."

BUNDLE_ID="io.github.isolatescope.isolatescope"
NAME="IsolateScope"

usage="usage: scripts/bundle-macos.sh [--universal] [--sign <identity>] [--install]"
install=false
universal=false
identity=""
while [ $# -gt 0 ]; do
  case "$1" in
    --install) install=true ;;
    --universal) universal=true ;;
    --sign)
      [ $# -ge 2 ] || { echo "$usage" >&2; exit 2; }
      identity=$2
      shift
      ;;
    *) echo "$usage" >&2; exit 2 ;;
  esac
  shift
done

[ "$(uname -s)" = Darwin ] || { echo "bundle-macos.sh only runs on macOS" >&2; exit 1; }

if $universal; then
  export MACOSX_DEPLOYMENT_TARGET=11.0
  for triple in aarch64-apple-darwin x86_64-apple-darwin; do
    cargo build --release --locked --target "$triple" -p isolatescope_app
  done
  binary=target/isolatescope-universal
  lipo -create -output "$binary" \
    target/aarch64-apple-darwin/release/isolatescope target/x86_64-apple-darwin/release/isolatescope
else
  cargo build --release --locked -p isolatescope_app
  binary=target/release/isolatescope
fi
version=$(sed -n '/^\[workspace.package\]/,/^\[/s/^version *= *"\(.*\)"/\1/p' Cargo.toml)

icns=assets/icon/macos/isolatescope.icns
[ -f "$icns" ] || assets/icon/build.sh

app=target/release/bundle/$NAME.app
rm -rf "$app"
mkdir -p "$app/Contents/MacOS" "$app/Contents/Resources"
cp "$binary" "$app/Contents/MacOS/isolatescope"
cp "$icns" "$app/Contents/Resources/isolatescope.icns"

cat > "$app/Contents/Info.plist" <<PLIST
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>CFBundleDevelopmentRegion</key><string>en</string>
  <key>CFBundleDisplayName</key><string>$NAME</string>
  <key>CFBundleExecutable</key><string>isolatescope</string>
  <key>CFBundleIconFile</key><string>isolatescope</string>
  <key>CFBundleIdentifier</key><string>$BUNDLE_ID</string>
  <key>CFBundleInfoDictionaryVersion</key><string>6.0</string>
  <key>CFBundleName</key><string>$NAME</string>
  <key>CFBundlePackageType</key><string>APPL</string>
  <key>CFBundleShortVersionString</key><string>$version</string>
  <key>CFBundleVersion</key><string>$version</string>
  <key>LSApplicationCategoryType</key><string>public.app-category.developer-tools</string>
  <key>LSMinimumSystemVersion</key><string>11.0</string>
  <key>NSHighResolutionCapable</key><true/>
  <key>NSSupportsAutomaticGraphicsSwitching</key><true/>
</dict>
</plist>
PLIST
plutil -lint "$app/Contents/Info.plist" >/dev/null

if [ -n "$identity" ]; then
  sign_args=(--options runtime --timestamp --sign "$identity")
else
  sign_args=(--sign - --timestamp=none)
fi
codesign --force "${sign_args[@]}" "$app"
codesign --verify --strict "$app"
echo "built $app ($version)"

if $install; then
  dest=/Applications/$NAME.app
  if pgrep -xq isolatescope; then
    echo "IsolateScope is running; quit it first so the copy in /Applications can be replaced" >&2
    exit 1
  fi
  rm -rf "$dest"
  ditto "$app" "$dest"
  # Make Finder and the Dock pick up the new icon straight away.
  /System/Library/Frameworks/CoreServices.framework/Frameworks/LaunchServices.framework/Support/lsregister -f "$dest"
  touch "$dest"
  echo "installed $dest"
fi
