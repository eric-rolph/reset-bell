#!/bin/sh
# Builds the shared Rust core for iPhones and the simulator, then writes ResetBell.xcodeproj.
# Needs Xcode, Rust and XcodeGen (brew install xcodegen).
set -eu
cd "$(dirname "$0")/.."
export IPHONEOS_DEPLOYMENT_TARGET=17.0
for target in ${1:-aarch64-apple-ios aarch64-apple-ios-sim}; do
  rustup target add "$target"
  cargo build --release --locked -p reset-bell-bridge --target "$target"
done
cd ios
xcodegen generate
