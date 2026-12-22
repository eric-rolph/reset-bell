#!/bin/sh
# Builds the shared Rust core for iPhones and the simulator, then writes ResetBell.xcodeproj.
# Needs Xcode, Rust and XcodeGen (brew install xcodegen).
set -eu
cd "$(dirname "$0")/.."
export IPHONEOS_DEPLOYMENT_TARGET=17.0
for target in ${1:-aarch64-apple-ios aarch64-apple-ios-sim}; do
  rustup target add "$target"
  # Only the static library. Xcode would prefer a dynamic one next to it, which a phone cannot find.
  rm -f "target/$target/release/libreset_bell_bridge.dylib"
  cargo rustc --release --locked -p reset-bell-bridge --target "$target" --crate-type staticlib
done
cd ios
xcodegen generate
