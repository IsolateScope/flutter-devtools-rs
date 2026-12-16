#!/usr/bin/env bash
# Tests for scripts/package-linux.sh. Run from anywhere: bash scripts/tests/package-linux-test.sh
set -euo pipefail
cd "$(dirname "$0")/../.."

script=scripts/package-linux.sh
failures=0

fail() { echo "FAIL: $1" >&2; failures=$((failures + 1)); }
pass() { echo "ok: $1"; }

work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT

version=9.9.9
top="isolatescope-$version-linux-x86_64"
archive="$work/out/$top.tar.gz"

printf '#!/bin/sh\necho dummy\n' > "$work/isolatescope"
chmod 755 "$work/isolatescope"

# A valid run produces the archive and exits 0.
status=0
out=$("$script" "$work/isolatescope" "$version" "$work/out" 2>&1) || status=$?
if [ "$status" -eq 0 ] && [ -f "$archive" ]; then
  pass "archive $top.tar.gz created"
else
  fail "package run: status $status, archive missing; output: $out"
fi

if [ -f "$archive" ]; then
  listing=$(tar -tzf "$archive")

  expected=("$top/bin/isolatescope" "$top/share/applications/io.github.isolatescope.isolatescope.desktop" "$top/LICENSE" "$top/README.txt")
  for size in 16 24 32 48 64 128 256 512; do
    expected+=("$top/share/icons/hicolor/${size}x${size}/apps/isolatescope.png")
  done
  for path in "${expected[@]}"; do
    if grep -qxF "$path" <<<"$listing"; then
      pass "archive lists $path"
    else
      fail "archive is missing $path"
    fi
  done

  # Every entry sits under the single top folder, with no ./ prefix.
  if grep -qvE "^$top(/|$)" <<<"$listing"; then
    fail "entries outside $top/ (or with a ./ prefix): $(grep -vE "^$top(/|$)" <<<"$listing" | tr '\n' ' ')"
  else
    pass "single top folder, no ./ prefixes"
  fi

  # Modes: bin/isolatescope 755, other files 644.
  verbose=$(tar -tvzf "$archive")
  if grep -E " $top/bin/isolatescope$" <<<"$verbose" | grep -q '^-rwxr-xr-x'; then
    pass "bin/isolatescope is mode 755"
  else
    fail "bin/isolatescope is not -rwxr-xr-x: $(grep -E " $top/bin/isolatescope$" <<<"$verbose")"
  fi
  bad=$(grep '^-' <<<"$verbose" | grep -v " $top/bin/isolatescope$" | grep -v '^-rw-r--r--' || true)
  if [ -z "$bad" ]; then
    pass "other files are mode 644"
  else
    fail "files not -rw-r--r--: $bad"
  fi

  # The desktop entry has the fixed values and validates when the tool exists.
  mkdir "$work/x"
  tar -xzf "$archive" -C "$work/x"
  desktop="$work/x/$top/share/applications/io.github.isolatescope.isolatescope.desktop"
  for line in 'Name=IsolateScope' 'Comment=A native profiler for Flutter apps' 'Exec=isolatescope' 'Icon=isolatescope' 'Categories=Development;Debugger;'; do
    if grep -qxF "$line" "$desktop"; then
      pass "io.github.isolatescope.isolatescope.desktop has $line"
    else
      fail "io.github.isolatescope.isolatescope.desktop is missing $line"
    fi
  done
  if command -v desktop-file-validate >/dev/null 2>&1; then
    if desktop-file-validate "$desktop"; then
      pass "desktop-file-validate"
    else
      fail "desktop-file-validate rejected io.github.isolatescope.isolatescope.desktop"
    fi
  else
    echo "skip: desktop-file-validate not installed"
  fi
  for needle in 'glibc 2.39' 'libxkbcommon' 'libvulkan' 'bin/isolatescope' '~/.local/share'; do
    if grep -qF "$needle" "$work/x/$top/README.txt"; then
      pass "README.txt mentions $needle"
    else
      fail "README.txt does not mention $needle"
    fi
  done
fi

# Missing binary: non-zero with a clear message.
status=0
out=$("$script" "$work/nope" "$version" "$work/out2" 2>&1) || status=$?
if [ "$status" -ne 0 ] && grep -q 'binary not found' <<<"$out"; then
  pass "missing binary rejected"
else
  fail "missing binary: status $status, output: $out"
fi

# Missing arguments: non-zero with usage.
status=0
out=$("$script" 2>&1) || status=$?
if [ "$status" -ne 0 ] && grep -q 'usage:' <<<"$out"; then
  pass "missing arguments rejected"
else
  fail "missing arguments: status $status, output: $out"
fi

if [ "$failures" -ne 0 ]; then
  echo "$failures failure(s)" >&2
  exit 1
fi
echo "all passed"
