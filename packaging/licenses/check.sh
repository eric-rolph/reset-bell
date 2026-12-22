#!/bin/sh
# Fails when a package that a finished app contains is not in THIRD-PARTY-LICENSES.txt.
set -eu
cd "$(dirname "$0")/../.."
listed=$(mktemp)
sed -nE 's/^  ([A-Za-z0-9_-]+ [0-9][^ ]*).*/\1/p' THIRD-PARTY-LICENSES.txt | sort -u > "$listed"
packages() { cargo tree --locked "$@" -e normal --prefix none -f '{p}' | awk '{ print $1, substr($2, 2) }'; }
missing=$({
  for target in x86_64-pc-windows-msvc x86_64-apple-darwin aarch64-apple-darwin; do packages -p reset-bell --target $target; done
  for target in aarch64-apple-ios aarch64-linux-android; do packages -p reset-bell-bridge --target $target; done
} | tr -d '\r' | grep -v '^reset-bell' | sort -u | comm -23 - "$listed")
if [ -n "$missing" ]; then
  echo "run packaging/licenses/update.sh, these are missing:"
  echo "$missing"
  exit 1
fi
echo "$(wc -l < "$listed") packages listed, none missing"
