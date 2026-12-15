#!/usr/bin/env bash
# Tests for scripts/release-version.sh. Run from anywhere: bash scripts/tests/release-version-test.sh
set -euo pipefail
cd "$(dirname "$0")/../.."

script=scripts/release-version.sh
failures=0

fail() { echo "FAIL: $1" >&2; failures=$((failures + 1)); }
pass() { echo "ok: $1"; }

cargo_version=$(sed -n '/^\[workspace.package\]/,/^\[/s/^version *= *"\(.*\)"/\1/p' Cargo.toml)

# No argument prints the workspace version.
out=$("$script")
if [[ "$out" =~ ^[0-9]+\.[0-9]+\.[0-9]+$ && "$out" == "$cargo_version" ]]; then
  pass "no argument prints $cargo_version"
else
  fail "no argument: got '$out', expected '$cargo_version'"
fi

# A matching tag exits 0 and prints the version.
if out=$("$script" "v$cargo_version") && [ "$out" = "$cargo_version" ]; then
  pass "matching tag v$cargo_version accepted"
else
  fail "matching tag v$cargo_version rejected or printed '$out'"
fi

# A mismatched tag exits non-zero with the message on stderr.
expected="tag v999.0.0 does not match Cargo version $cargo_version (expected v$cargo_version)"
if err=$("$script" v999.0.0 2>&1 >/dev/null); then
  fail "mismatched tag v999.0.0 exited 0"
elif [ "$err" = "$expected" ]; then
  pass "mismatched tag rejected with message"
else
  fail "mismatched tag message: got '$err', expected '$expected'"
fi

# A tag without the v prefix is rejected.
if "$script" "$cargo_version" >/dev/null 2>&1; then
  fail "tag without v prefix exited 0"
else
  pass "tag without v prefix rejected"
fi

if [ "$failures" -ne 0 ]; then
  echo "$failures failure(s)" >&2
  exit 1
fi
echo "all passed"
