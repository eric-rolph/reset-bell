#!/bin/sh
# Rewrites THIRD-PARTY-LICENSES.txt after a change of the dependencies.
# Needs cargo-about: cargo install --locked cargo-about --features cli --version 0.9.3
set -eu
cd "$(dirname "$0")/../.."
cargo about generate --workspace --locked --fail -c packaging/licenses/about.toml packaging/licenses/about.hbs \
  -o THIRD-PARTY-LICENSES.txt
