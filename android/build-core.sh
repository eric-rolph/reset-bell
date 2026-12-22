#!/bin/sh
# Builds the shared Rust core for Android. Needs Rust and the Android NDK (ANDROID_NDK_HOME).
#   android/build-core.sh              all phones and emulators
#   android/build-core.sh x86_64       only this one, as a debug build needs
set -eu
cd "$(dirname "$0")/.."
mkdir -p android/app/src/main/assets
cp THIRD-PARTY-LICENSES.txt android/app/src/main/assets/
bin=$(echo "$ANDROID_NDK_HOME"/toolchains/llvm/prebuilt/*/bin)
# Newer phones load memory in 16 KB pages, and Google Play requires support for them.
export RUSTFLAGS="-C link-arg=-Wl,-z,max-page-size=16384 -C strip=symbols"
export CARGO_TARGET_AARCH64_LINUX_ANDROID_LINKER="$bin/aarch64-linux-android26-clang"
export CARGO_TARGET_ARMV7_LINUX_ANDROIDEABI_LINKER="$bin/armv7a-linux-androideabi26-clang"
export CARGO_TARGET_X86_64_LINUX_ANDROID_LINKER="$bin/x86_64-linux-android26-clang"
for abi in ${1:-arm64-v8a armeabi-v7a x86_64}; do
  case $abi in
    arm64-v8a) target=aarch64-linux-android ;;
    armeabi-v7a) target=armv7-linux-androideabi ;;
    x86_64) target=x86_64-linux-android ;;
    *) echo "unknown: $abi"; exit 1 ;;
  esac
  rustup target add "$target"
  cargo build --release --locked -p reset-bell-bridge --target "$target"
  mkdir -p "android/app/src/main/jniLibs/$abi"
  cp "target/$target/release/libreset_bell_bridge.so" "android/app/src/main/jniLibs/$abi/"
done
