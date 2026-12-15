#!/usr/bin/env bash
# Tests for scripts/bundle-macos.sh. Run from anywhere: bash scripts/tests/bundle-macos-test.sh
# Builds release binaries, so the first run is slow.
set -euo pipefail
cd "$(dirname "$0")/../.."

if [ "$(uname -s)" != Darwin ]; then
  echo "skip: bundle-macos tests only run on macOS"
  exit 0
fi

script=scripts/bundle-macos.sh
app=target/release/bundle/IsolateScope.app
bin=$app/Contents/MacOS/isolatescope
failures=0

fail() { echo "FAIL: $1" >&2; failures=$((failures + 1)); }
pass() { echo "ok: $1"; }

cargo_version=$(sed -n '/^\[workspace.package\]/,/^\[/s/^version *= *"\(.*\)"/\1/p' Cargo.toml)

# Case A: no flags builds a locally signed bundle for this Mac.
"$script"
id=$(plutil -extract CFBundleIdentifier raw "$app/Contents/Info.plist")
if [ "$id" = io.github.isolatescope.isolatescope ]; then
  pass "bundle identifier is $id"
else
  fail "bundle identifier: got '$id', expected 'io.github.isolatescope.isolatescope'"
fi
if codesign --verify --strict "$app"; then
  pass "default bundle passes codesign verification"
else
  fail "default bundle failed codesign verification"
fi
out=$("$bin" --version)
if [ "$out" = "isolatescope $cargo_version" ]; then
  pass "bundled binary prints '$out'"
else
  fail "bundled binary --version: got '$out', expected 'isolatescope $cargo_version'"
fi

# An unknown flag exits 2 and the usage line lists all three flags.
status=0
err=$("$script" --bogus 2>&1 >/dev/null) || status=$?
if [ "$status" -eq 2 ] && [[ "$err" == *--universal* && "$err" == *--sign* && "$err" == *--install* ]]; then
  pass "unknown flag exits 2 with usage listing all flags"
else
  fail "unknown flag: status $status, stderr '$err'"
fi

# Case B: --universal produces a fat binary.
installed=$(rustup target list --installed)
if [[ "$installed" == *aarch64-apple-darwin* && "$installed" == *x86_64-apple-darwin* ]]; then
  "$script" --universal
  archs=$(lipo -archs "$bin")
  if [[ " $archs " == *" arm64 "* && " $archs " == *" x86_64 "* ]]; then
    pass "universal binary has archs: $archs"
  else
    fail "universal archs: got '$archs', expected arm64 and x86_64"
  fi
  if codesign --verify --strict "$app"; then
    pass "universal bundle passes codesign verification"
  else
    fail "universal bundle failed codesign verification"
  fi
else
  echo "skip: --universal needs both aarch64-apple-darwin and x86_64-apple-darwin installed"
fi

if [ "$failures" -ne 0 ]; then
  echo "$failures failure(s)" >&2
  exit 1
fi
echo "all passed"
