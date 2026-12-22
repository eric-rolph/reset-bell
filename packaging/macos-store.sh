#!/bin/sh
# Turns dist/Reset Bell.app into dist/reset-bell-macos-store.pkg for App Store Connect.
# Needs, from a paid Apple Developer account: the "Apple Distribution" and "Mac Installer
# Distribution" certificates in the keychain, and a Mac App Store provisioning profile.
#   TEAM_ID=ABCDE12345 PROFILE=reset-bell.provisionprofile packaging/macos-store.sh
set -eu
cd "$(dirname "$0")/.."
: "${TEAM_ID:?set TEAM_ID}" "${PROFILE:?set PROFILE to the provisioning profile}"
packaging/macos.sh
app="dist/Reset Bell.app"
id=$(plutil -extract CFBundleIdentifier raw "$app/Contents/Info.plist")
cp "$PROFILE" "$app/Contents/embedded.provisionprofile"
cp packaging/macos.entitlements dist/store.entitlements
plutil -insert 'com\.apple\.application-identifier' -string "$TEAM_ID.$id" dist/store.entitlements
plutil -insert 'com\.apple\.developer\.team-identifier' -string "$TEAM_ID" dist/store.entitlements
xattr -cr "$app"
codesign --force --sign "Apple Distribution" --entitlements dist/store.entitlements "$app"
codesign --verify --strict "$app"
# The full name of this certificate contains the developer's name.
installer=$(security find-identity -v | grep -oE '"(3rd Party Mac Developer Installer|Mac Installer Distribution): [^"]*"' | head -n 1 | tr -d '"')
: "${installer:?no Mac Installer Distribution certificate in the keychain}"
productbuild --component "$app" /Applications --sign "$installer" \
  dist/reset-bell-macos-store.pkg
echo "Upload dist/reset-bell-macos-store.pkg with Transporter."
