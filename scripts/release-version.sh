#!/usr/bin/env bash
# Print the Cargo workspace version. With a tag argument, also check the tag is v<version> so a
# release workflow stops before building when the tag and Cargo.toml disagree.
#
#   scripts/release-version.sh          # prints e.g. 0.1.0
#   scripts/release-version.sh v0.1.0   # prints 0.1.0, or exits 1 if the tag does not match
set -euo pipefail
cd "$(dirname "$0")/.."

version=$(sed -n '/^\[workspace.package\]/,/^\[/s/^version *= *"\(.*\)"/\1/p' Cargo.toml)
[ -n "$version" ] || { echo "no version found in [workspace.package] of Cargo.toml" >&2; exit 1; }

if [ $# -gt 1 ]; then
  echo "usage: scripts/release-version.sh [<tag>]" >&2
  exit 2
fi

if [ $# -eq 1 ] && [ "$1" != "v$version" ]; then
  echo "tag $1 does not match Cargo version $version (expected v$version)" >&2
  exit 1
fi

echo "$version"
