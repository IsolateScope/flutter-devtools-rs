#!/usr/bin/env bash
# Notarize a signed .dmg (or .zip/.pkg) with Apple's notary service, wait for the verdict, then staple
# the ticket and validate it. Authenticates with an App Store Connect API key:
#
#   APPLE_API_KEY_PATH   path to the AuthKey_<id>.p8 file
#   APPLE_API_KEY_ID     the key id
#   APPLE_API_ISSUER_ID  the issuer id
#
# Exits 2 if a variable is unset or empty, and 1 if Apple does not accept the submission (the
# notarytool log is printed first). Secrets and key contents are never printed.
set -euo pipefail

usage="usage: scripts/notarize-macos.sh <file>"
[ $# -eq 1 ] || { echo "$usage" >&2; exit 2; }
file=$1

missing=()
for var in APPLE_API_KEY_PATH APPLE_API_KEY_ID APPLE_API_ISSUER_ID; do
  [ -n "${!var:-}" ] || missing+=("$var")
done
if [ "${#missing[@]}" -gt 0 ]; then
  echo "missing environment variable(s): ${missing[*]}" >&2
  exit 2
fi

[ "$(uname -s)" = Darwin ] || { echo "notarize-macos.sh only runs on macOS" >&2; exit 1; }
[ -f "$file" ] || { echo "file not found: $file" >&2; exit 1; }
[ -f "$APPLE_API_KEY_PATH" ] || { echo "APPLE_API_KEY_PATH does not point to a file" >&2; exit 1; }

creds=(--key "$APPLE_API_KEY_PATH" --key-id "$APPLE_API_KEY_ID" --issuer "$APPLE_API_ISSUER_ID")

echo "submitting $file for notarization (waiting for the verdict)"
rc=0
result=$(xcrun notarytool submit "$file" "${creds[@]}" --wait --output-format json) || rc=$?
echo "$result"

json_field() { printf '%s' "$result" | plutil -extract "$1" raw -o - - 2>/dev/null || true; }
status=$(json_field status)
id=$(json_field id)

if [ "$status" != Accepted ]; then
  echo "notarization failed: status '${status:-unknown}' (notarytool exit $rc)" >&2
  if [ -n "$id" ]; then
    xcrun notarytool log "$id" "${creds[@]}" >&2 || true
  fi
  exit 1
fi

xcrun stapler staple "$file"
xcrun stapler validate "$file"
echo "notarized and stapled $file"
