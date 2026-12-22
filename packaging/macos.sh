#!/bin/sh
# Builds "dist/Reset Bell.app" for Apple silicon and Intel, plus a zip of it.
set -eu
cd "$(dirname "$0")/.."

app="dist/Reset Bell.app"
version=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -n 1)
export MACOSX_DEPLOYMENT_TARGET=13.0

for target in aarch64-apple-darwin x86_64-apple-darwin; do
  rustup target add "$target"
  cargo build --release --locked --target "$target"
done

rm -rf "$app"
mkdir -p "$app/Contents/MacOS" "$app/Contents/Resources"
lipo -create -output "$app/Contents/MacOS/reset-bell" \
  target/aarch64-apple-darwin/release/reset-bell target/x86_64-apple-darwin/release/reset-bell

icons=$(mktemp -d)/icon.iconset
mkdir "$icons"
for size in 16 32 128 256 512; do
  sips -z $size $size assets/icon-1024.png --out "$icons/icon_${size}x${size}.png" >/dev/null
  double=$((size * 2))
  sips -z $double $double assets/icon-1024.png --out "$icons/icon_${size}x${size}@2x.png" >/dev/null
done
iconutil -c icns "$icons" -o "$app/Contents/Resources/icon.icns"

cat > "$app/Contents/Info.plist" <<EOF
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0"><dict>
  <key>CFBundleIdentifier</key><string>io.github.eric-rolph.reset-bell</string>
  <key>CFBundleName</key><string>Reset Bell</string>
  <key>CFBundleExecutable</key><string>reset-bell</string>
  <key>CFBundleIconFile</key><string>icon</string>
  <key>CFBundlePackageType</key><string>APPL</string>
  <key>CFBundleShortVersionString</key><string>$version</string>
  <key>CFBundleVersion</key><string>$version</string>
  <key>LSMinimumSystemVersion</key><string>13.0</string>
  <key>LSUIElement</key><true/>
  <key>LSApplicationCategoryType</key><string>public.app-category.developer-tools</string>
  <key>ITSAppUsesNonExemptEncryption</key><false/>
  <key>NSHumanReadableCopyright</key><string>Copyright © 2026 Eric Rolph</string>
</dict></plist>
EOF

# An ad-hoc signature: enough to run, but not verified by Apple. Every build runs in the sandbox that
# the App Store requires, so that there is only one version to test.
codesign --force --sign - --options runtime --entitlements packaging/macos.entitlements "$app"
codesign --verify --strict "$app"
ditto -c -k --keepParent "$app" dist/reset-bell-macos.zip
