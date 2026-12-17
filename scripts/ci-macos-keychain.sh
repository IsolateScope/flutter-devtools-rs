#!/usr/bin/env bash
# Temporary signing keychain for CI. `setup` imports the Developer ID certificate into a throwaway
# keychain, makes it available to codesign, and publishes the signing identity as the `identity`
# step output; `teardown` deletes the keychain and restores the previous search list.
#
#   scripts/ci-macos-keychain.sh setup      # needs MACOS_CERT_P12 (base64 .p12) and MACOS_CERT_PASSWORD
#   scripts/ci-macos-keychain.sh teardown   # safe to run even if setup failed part-way, or never ran
#
# State lives in $RUNNER_TEMP (a fixed per-user folder under $TMPDIR when run locally). Secret values
# are never printed; do not enable `set -x` here.
set -euo pipefail

usage="usage: scripts/ci-macos-keychain.sh setup|teardown"
[ $# -eq 1 ] || { echo "$usage" >&2; exit 2; }
mode=$1

if [ -n "${RUNNER_TEMP:-}" ]; then
  dir=$RUNNER_TEMP
else
  dir=${TMPDIR:-/tmp}/isolatescope-ci-keychain-$(id -u)
fi
keychain=$dir/isolatescope-release.keychain-db
saved_list=$dir/isolatescope-release.keychain-list
p12=$dir/isolatescope-release-cert.p12

teardown() {
  rm -f "$p12"
  if [ -e "$keychain" ]; then
    security delete-keychain "$keychain" >/dev/null 2>&1 || true
  fi
  if [ -f "$saved_list" ]; then
    local previous=() line
    while IFS= read -r line; do
      [ -z "$line" ] || previous+=("$line")
    done < "$saved_list"
    if [ "${#previous[@]}" -gt 0 ]; then
      security list-keychains -d user -s "${previous[@]}" >/dev/null 2>&1 || true
    fi
    rm -f "$saved_list"
  fi
}

setup() {
  if [ -z "${MACOS_CERT_P12:-}" ]; then
    echo "MACOS_CERT_P12 is empty: signing secrets are not available to this run" >&2
    exit 2
  fi
  # A PKCS#12 export may have a blank password. Pass it explicitly to security
  # and let the importer validate it, without falling back to an interactive prompt.
  if [ -z "${MACOS_CERT_PASSWORD+x}" ]; then
    echo "MACOS_CERT_PASSWORD is unset: signing secrets are not available to this run" >&2
    exit 2
  fi
  [ "$(uname -s)" = Darwin ] || { echo "ci-macos-keychain.sh only runs on macOS" >&2; exit 1; }

  mkdir -p "$dir"
  chmod 700 "$dir" 2>/dev/null || true
  # Anything that goes wrong from here on leaves nothing behind and the search list as it was.
  trap 'status=$?; [ "$status" -eq 0 ] || teardown' EXIT

  # Remember the search list first, so teardown can restore it however far setup got.
  security list-keychains -d user | sed 's/^[[:space:]]*"//; s/"[[:space:]]*$//' > "$saved_list"

  local keychain_password
  keychain_password=$(openssl rand -base64 24)

  (umask 077; printf '%s' "$MACOS_CERT_P12" | base64 --decode > "$p12") \
    || { echo "MACOS_CERT_P12 is not valid base64" >&2; exit 1; }

  security create-keychain -p "$keychain_password" "$keychain"
  security set-keychain-settings -lut 21600 "$keychain"
  security unlock-keychain -p "$keychain_password" "$keychain"
  if ! security import "$p12" -k "$keychain" -P "$MACOS_CERT_PASSWORD" -f pkcs12 -T /usr/bin/codesign >/dev/null 2>&1; then
    echo "could not import MACOS_CERT_P12 (wrong MACOS_CERT_PASSWORD or not a .p12 certificate)" >&2
    exit 1
  fi
  rm -f "$p12"
  # Let codesign use the key without a UI prompt, which would hang a headless runner.
  security set-key-partition-list -S apple-tool:,apple:,codesign: -s -k "$keychain_password" "$keychain" >/dev/null 2>&1

  # Put the new keychain first, ahead of the previous ones.
  local previous=() line
  while IFS= read -r line; do
    [ -z "$line" ] || previous+=("$line")
  done < "$saved_list"
  security list-keychains -d user -s "$keychain" ${previous[@]+"${previous[@]}"} >/dev/null

  local identity
  identity=$(security find-identity -v -p codesigning "$keychain" \
    | sed -n '/"Developer ID Application:/{s/^[^"]*"\(.*\)"[^"]*$/\1/p;q;}')
  if [ -z "$identity" ]; then
    echo "no 'Developer ID Application' signing identity found in the imported certificate; refusing to continue (an empty identity would silently fall back to ad hoc signing)" >&2
    exit 1
  fi

  if [ -n "${GITHUB_OUTPUT:-}" ]; then
    printf 'identity=%s\n' "$identity" >> "$GITHUB_OUTPUT"
  fi
  trap - EXIT
  echo "signing keychain ready, identity: $identity"
}

case "$mode" in
  setup) setup ;;
  teardown) teardown ;;
  *) echo "$usage" >&2; exit 2 ;;
esac
