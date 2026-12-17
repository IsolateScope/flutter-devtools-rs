#!/usr/bin/env bash
# Tests for scripts/dmg-macos.sh, scripts/notarize-macos.sh and scripts/ci-macos-keychain.sh.
# Run from anywhere: bash scripts/tests/macos-release-scripts-test.sh
# Real signing and notarization need secrets and are not exercised here; this covers the DMG layout
# and the argument/secret validation paths that run without credentials.
set -euo pipefail
cd "$(dirname "$0")/../.."

if [ "$(uname -s)" != Darwin ]; then
  echo "skip: macOS release script tests only run on macOS"
  exit 0
fi

dmg_script=scripts/dmg-macos.sh
notarize_script=scripts/notarize-macos.sh
keychain_script=scripts/ci-macos-keychain.sh
app=target/release/bundle/IsolateScope.app
failures=0
work=$(mktemp -d)
mount_point=""

cleanup() {
  [ -z "$mount_point" ] || hdiutil detach -quiet "$mount_point" >/dev/null 2>&1 || true
  rm -rf "$work"
}
trap cleanup EXIT

fail() { echo "FAIL: $1" >&2; failures=$((failures + 1)); }
pass() { echo "ok: $1"; }

# The scripts must exist and be executable before anything else is worth checking.
for s in "$dmg_script" "$notarize_script" "$keychain_script"; do
  if [ -x "$s" ]; then
    pass "$s is executable"
  else
    fail "$s is missing or not executable"
  fi
done
if [ "$failures" -ne 0 ]; then
  echo "$failures failure(s)" >&2
  exit 1
fi

# --- dmg-macos.sh -------------------------------------------------------------------------------
[ -d "$app" ] || scripts/bundle-macos.sh
version=$(plutil -extract CFBundleShortVersionString raw "$app/Contents/Info.plist")
dmg=$work/isolatescope-test.dmg

status=0
out=$("$dmg_script" "$app" "$dmg" 2>&1) || status=$?
if [ "$status" -eq 0 ] && [ -f "$dmg" ]; then
  pass "dmg-macos.sh creates the DMG"
else
  fail "dmg-macos.sh: status $status, output '$out'"
fi

mount_point=$work/mnt
mkdir "$mount_point"
status=0
out=$(hdiutil attach -readonly -nobrowse -mountpoint "$mount_point" "$dmg" 2>&1) || status=$?
if [ "$status" -eq 0 ]; then
  pass "DMG mounts read-only"
  if [ -d "$mount_point/IsolateScope.app" ]; then
    pass "DMG contains IsolateScope.app"
  else
    fail "DMG has no IsolateScope.app (contents: $(ls -A "$mount_point"))"
  fi
  if [ -L "$mount_point/Applications" ] && [ "$(readlink "$mount_point/Applications")" = /Applications ]; then
    pass "DMG contains an Applications link to /Applications"
  else
    fail "DMG has no Applications symlink to /Applications"
  fi
  if diskutil info "$mount_point" 2>/dev/null | grep -q "Volume Name: *IsolateScope $version\$"; then
    pass "volume name is 'IsolateScope $version'"
  else
    fail "volume name is not 'IsolateScope $version'"
  fi
  hdiutil detach -quiet "$mount_point" || fail "could not detach $mount_point"
  mount_point=""
else
  fail "DMG did not mount: $out"
fi

fmt=$(hdiutil imageinfo "$dmg" 2>/dev/null | sed -n 's/^Format: *//p' || true)
if [ "$fmt" = UDZO ]; then
  pass "DMG format is UDZO"
else
  fail "DMG format: got '$fmt', expected UDZO"
fi

status=0
err=$("$dmg_script" "$app" 2>&1 >/dev/null) || status=$?
if [ "$status" -eq 2 ] && [[ "$err" == *usage* ]]; then
  pass "dmg-macos.sh without an output path exits 2 with usage"
else
  fail "dmg-macos.sh missing arg: status $status, stderr '$err'"
fi

# --- notarize-macos.sh --------------------------------------------------------------------------
status=0
err=$(env -u APPLE_API_KEY_PATH -u APPLE_API_KEY_ID -u APPLE_API_ISSUER_ID "$notarize_script" "$dmg" 2>&1 >/dev/null) || status=$?
if [ "$status" -eq 2 ] && [[ "$err" == *APPLE_API_KEY_PATH* ]]; then
  pass "notarize-macos.sh without variables exits 2 naming APPLE_API_KEY_PATH"
else
  fail "notarize-macos.sh unset vars: status $status, stderr '$err'"
fi

status=0
err=$(env -u APPLE_API_KEY_ID APPLE_API_KEY_PATH=/nonexistent APPLE_API_ISSUER_ID=x "$notarize_script" "$dmg" 2>&1 >/dev/null) || status=$?
if [ "$status" -eq 2 ] && [[ "$err" == *APPLE_API_KEY_ID* ]]; then
  pass "notarize-macos.sh names APPLE_API_KEY_ID when only that one is missing"
else
  fail "notarize-macos.sh missing key id: status $status, stderr '$err'"
fi

# --- ci-macos-keychain.sh -----------------------------------------------------------------------
expected="MACOS_CERT_P12 is empty: signing secrets are not available to this run"
status=0
err=$(env -u MACOS_CERT_P12 -u MACOS_CERT_PASSWORD RUNNER_TEMP="$work" "$keychain_script" setup 2>&1 >/dev/null) || status=$?
if [ "$status" -eq 2 ] && [[ "$err" == *"$expected"* ]]; then
  pass "ci-macos-keychain.sh setup without secrets exits 2 with message"
else
  fail "keychain setup unset secrets: status $status, stderr '$err'"
fi

status=0
err=$(MACOS_CERT_P12="" MACOS_CERT_PASSWORD=x RUNNER_TEMP="$work" "$keychain_script" setup 2>&1 >/dev/null) || status=$?
if [ "$status" -eq 2 ] && [[ "$err" == *"$expected"* ]]; then
  pass "ci-macos-keychain.sh setup with an empty MACOS_CERT_P12 exits 2 with message"
else
  fail "keychain setup empty secret: status $status, stderr '$err'"
fi

status=0
err=$(MACOS_CERT_P12=abc env -u MACOS_CERT_PASSWORD RUNNER_TEMP="$work" "$keychain_script" setup 2>&1 >/dev/null) || status=$?
if [ "$status" -eq 2 ] && [[ "$err" == *MACOS_CERT_PASSWORD* ]]; then
  pass "ci-macos-keychain.sh setup names MACOS_CERT_PASSWORD when it is missing"
else
  fail "keychain setup missing password: status $status, stderr '$err'"
fi

# An explicit blank password must reach the importer, which still rejects invalid data.
status=0
err=$(MACOS_CERT_P12=bm90LWEtcDEy MACOS_CERT_PASSWORD="" RUNNER_TEMP="$work" "$keychain_script" setup 2>&1 >/dev/null) || status=$?
if [ "$status" -eq 1 ] && [[ "$err" == *"could not import MACOS_CERT_P12"* ]]; then
  pass "blank password reaches the importer and invalid data is rejected"
else
  fail "keychain setup blank password: status $status, stderr '$err'"
fi

# A failed setup must not leave a keychain behind or change the search list.
before=$(security list-keychains -d user)
status=0
MACOS_CERT_P12=bm90LWEtcDEy MACOS_CERT_PASSWORD=x RUNNER_TEMP="$work" "$keychain_script" setup >/dev/null 2>&1 || status=$?
RUNNER_TEMP="$work" "$keychain_script" teardown >/dev/null 2>&1 || true
after=$(security list-keychains -d user)
if [ "$status" -ne 0 ]; then
  pass "setup with a corrupt certificate fails (status $status)"
else
  fail "setup with a corrupt certificate exited 0"
fi
if [ "$before" = "$after" ]; then
  pass "keychain search list is unchanged after failed setup and teardown"
else
  fail "keychain search list changed: before '$before', after '$after'"
fi

# A valid certificate that is not a Developer ID Application identity must fail setup (never an empty
# identity downstream), write nothing to GITHUB_OUTPUT, and leave no keychain behind. The certificate
# is a throwaway self-signed one made here.
if openssl req -x509 -newkey rsa:2048 -nodes -keyout "$work/k.pem" -out "$work/c.pem" -days 2 \
     -subj "/CN=Test Self Signed" 2>/dev/null \
   && openssl pkcs12 -export -legacy -inkey "$work/k.pem" -in "$work/c.pem" -out "$work/t.p12" -password pass:pw 2>/dev/null; then
  before=$(security list-keychains -d user)
  status=0
  err=$(MACOS_CERT_P12=$(base64 < "$work/t.p12") MACOS_CERT_PASSWORD=pw RUNNER_TEMP="$work" \
    GITHUB_OUTPUT="$work/github-output" "$keychain_script" setup 2>&1 >/dev/null) || status=$?
  if [ "$status" -ne 0 ] && [[ "$err" == *"Developer ID Application"* ]] && [ ! -s "$work/github-output" ] \
     && [ ! -e "$work/isolatescope-release.keychain-db" ] && [ "$before" = "$(security list-keychains -d user)" ]; then
    pass "setup without a Developer ID identity fails, writes no output and cleans up"
  else
    fail "no-identity setup: status $status, stderr '$err'"
  fi
else
  echo "skip: could not generate a throwaway certificate with openssl"
fi

# teardown with nothing to tear down is a no-op that succeeds.
status=0
out=$(RUNNER_TEMP="$work/empty" "$keychain_script" teardown 2>&1) || status=$?
if [ "$status" -eq 0 ]; then
  pass "teardown without a prior setup exits 0"
else
  fail "teardown without setup: status $status, output '$out'"
fi

if [ "$failures" -ne 0 ]; then
  echo "$failures failure(s)" >&2
  exit 1
fi
echo "all passed"
