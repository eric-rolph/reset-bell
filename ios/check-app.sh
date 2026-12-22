#!/bin/sh
# Checks a finished build for real iPhones for mistakes that the simulator does not show.
#   ios/check-app.sh path/to/ResetBell.app
set -eu
app=$1
echo "--- libraries: only the system's own, because the app brings none"
otool -L "$app/ResetBell" | tail -n +2
if otool -L "$app/ResetBell" | tail -n +2 | grep -vE "^[[:space:]]+(/usr/lib|/System/Library)/"; then
  echo "this library would be missing on a phone, and the app would not start"
  exit 1
fi
echo "--- functions for which Apple wants a reason in PrivacyInfo.xcprivacy"
used=$(nm -u "$app/ResetBell" | grep -oE "(_f?l?stat|_fstatat|_getattrlist(at|bulk)?|_fgetattrlist|_mach_absolute_time|_f?statv?fs|NSUserDefaults|UIUserInterfaceActiveKeyboards)$" | sort -u)
echo "$used"
if echo "$used" | grep -vE "^(_f?l?stat|_fstatat)$"; then
  echo "PrivacyInfo.xcprivacy does not mention these"
  exit 1
fi
plutil -p "$app/PrivacyInfo.xcprivacy" | grep FileTimestamp
test -s "$app/THIRD-PARTY-LICENSES.txt"
