#!/bin/sh
# Uses the built app like a person would: allows its notifications, clicks its menu and a banner, and
# starts it at login. For throwaway CI machines only: it changes settings and moves the mouse.
set -eu
cd "$(dirname "$0")/../.."
trap 'if [ $? -ne 0 ]; then screencapture -x shots/failed.png; pgrep -lx reset-bell; tail -n 20 ./*.log; ls "$HOME/Library/Logs/DiagnosticReports"; fi' EXIT
app="/Applications/Reset Bell.app"
container="$HOME/Library/Containers/io.github.eric-rolph.reset-bell/Data"
state="$container/Library/Application Support/Reset Bell/state.json"
mkdir -p shots
rm -rf "$app"
cp -R "dist/Reset Bell.app" "$app"

# GitHub's machines have Notification Center turned off.
launchctl load -w /System/Library/LaunchAgents/com.apple.notificationcenterui.plist
sleep 4

# Exactly this many notifications, no more and no fewer.
delivered() {
  cat "$1"
  if grep -E "not accepted|turned off|error=" "$1"; then exit 1; fi
  count=$(grep -c "notification delivered" "$1" || true)
  if test "$count" -ne "$2"; then echo "expected $2 notifications, got $count"; exit 1; fi
}
menu() { osascript -l JavaScript tests/mac/click.js menu "$@"; }
stop() { pkill -x reset-bell; sleep 1; }

echo "--- first run"
open --stderr "$PWD/first.log" "$app"
sleep 8
test -f "$state" # in the sandbox, and the trackers could be read from there
delivered first.log 0 # nothing before the user allows it
osascript tests/mac/allow.applescript
for i in 1 2 3; do screencapture -x "shots/first-run-$i.png"; sleep 1; done
delivered first.log 1
stop

echo "--- restart: nothing new, so nothing to say"
open --stderr "$PWD/restart.log" "$app"
sleep 8
delivered restart.log 0

echo "--- menu"
menu | tee menu.txt
grep -q "^\[ \] Start at login" menu.txt
grep -q "5 trackers" menu.txt
# Times are in the user's time zone, although the app cannot read much from inside the sandbox.
newest=$(jq -r '[.events[] | select(.kind != "announced")] | max_by(.date) | .date' "$state")
local_time=$(date -r "$(date -juf "%Y-%m-%dT%H:%M:%SZ" "$newest" +%s)" "+%b %-d, %-I:%M %p")
echo "newest: $newest, here $local_time"
grep -qF "$local_time" menu.txt
saved=$(sed -n 's/^\[ \] \(Saved resets you may still have: .*\)/\1/p' menu.txt)
test -n "$saved"
# A submenu makes this the active app, for which macOS treats notifications differently. The one below
# has to appear all the same.
if test "${saved##*: }" = none; then saved="Notify me about"; fi
osascript -l JavaScript tests/mac/click.js submenu "$saved" "$PWD/shots/submenu.png" | tee submenu.txt
if test "$saved" != "Notify me about"; then
  test "$(grep -cE "use it by|some plans until|for the deadline" submenu.txt)" -eq "${saved##*: }"
fi
for i in 1 2 3; do menu "Check now" > menu.txt; done
sleep 6
delivered restart.log 0

echo "--- a click on a notification opens the announcement"
menu "Send a test notification" > menu.txt
osascript -l JavaScript tests/mac/click.js banner "Test: this is how a reset looks" "$PWD/shots/banner.png"
sleep 6
screencapture -x shots/clicked.png
delivered restart.log 1
cat restart.log
grep 'clicked: Some("https://github.com/eric-rolph/reset-bell")' restart.log
pgrep -x Safari
pkill -x Safari

echo "--- start at login, on and off again"
menu "Start at login" > menu.txt
sleep 2
screencapture -x shots/login-item.png
menu | grep "\[x\] Start at login"
menu "Start at login" > menu.txt
sleep 2
menu | grep "\[ \] Start at login"
delivered restart.log 1
menu "Quit Reset Bell" > menu.txt
sleep 2
if pgrep -x reset-bell; then echo "still running after Quit"; exit 1; fi

echo "--- opened at login, with a newest reset it has not seen"
jq '.events |= (sort_by(.date) | reverse | .[1:]) | .last_success = null' "$state" > state.tmp
cp state.tmp "$state"
cat > login.plist <<P
<?xml version="1.0" encoding="UTF-8"?>
<plist version="1.0"><dict><key>Label</key><string>reset-bell-check</string>
<key>ProgramArguments</key><array><string>/usr/bin/open</string><string>--stderr</string><string>$PWD/login.log</string><string>$app</string></array>
<key>RunAtLoad</key><true/></dict></plist>
P
launchctl bootstrap "gui/$(id -u)" login.plist
for i in 1 2 3 4; do sleep 2; screencapture -x "shots/login-$i.png"; done
delivered login.log 1
stop
