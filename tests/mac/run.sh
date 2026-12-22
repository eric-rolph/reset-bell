#!/bin/sh
# Opens the built app like a user would, allows its notifications and checks that macOS shows them,
# on the first run and when started at login. For throwaway CI machines only: it changes settings.
set -eu
cd "$(dirname "$0")/../.."
app="/Applications/Reset Bell.app"
container="$HOME/Library/Containers/io.github.eric-rolph.reset-bell/Data"
state="$container/Library/Application Support/Reset Bell/state.json"
mkdir -p shots
rm -rf "$app"
cp -R "dist/Reset Bell.app" "$app"

# GitHub's machines have Notification Center turned off.
launchctl load -w /System/Library/LaunchAgents/com.apple.notificationcenterui.plist
sleep 4

delivered() {
  cat "$1"
  if grep -E "not accepted|turned off|error=" "$1"; then exit 1; fi
  test "$(grep -c "notification delivered" "$1")" -ge "$2"
}

echo "--- first run"
open --stderr "$PWD/first.log" "$app"
sleep 8
test -f "$state" # in the sandbox, and the trackers could be read from there
if grep "notification delivered" first.log; then echo "delivered without permission"; exit 1; fi
osascript tests/mac/allow.applescript
for i in 1 2 3; do screencapture -x "shots/first-run-$i.png"; sleep 1; done
delivered first.log 1
pkill -x reset-bell
sleep 1

echo "--- restart: nothing new, so nothing to say"
open --stderr "$PWD/restart.log" "$app"
sleep 8
delivered restart.log 0
pkill -x reset-bell
sleep 1

echo "--- start at login, with a newest reset it has not seen"
jq '.events |= (sort_by(.date) | reverse | .[1:]) | .last_success = null' "$state" > state.tmp
cp state.tmp "$state"
cat > login.plist <<P
<?xml version="1.0" encoding="UTF-8"?>
<plist version="1.0"><dict><key>Label</key><string>reset-bell-check</string>
<key>ProgramArguments</key><array><string>/usr/bin/open</string><string>--stderr</string><string>$PWD/login.log</string><string>$app</string></array>
<key>RunAtLoad</key><true/></dict></plist>
P
launchctl bootstrap "gui/$(id -u)" login.plist
sleep 8
screencapture -x shots/login.png
delivered login.log 0
pgrep -x reset-bell
pkill -x reset-bell
