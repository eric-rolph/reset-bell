#!/bin/sh
# Tests the files in apks/ on a running emulator: first the test suite with the debug build, then the
# finished release build as a user has it.
set -eu
cd "$(dirname "$0")"
app=io.github.ericrolph.resetbell
mkdir -p shots
adb root || true # so that the time zone can be set
adb wait-for-device
adb shell setprop persist.sys.timezone America/Denver || true
adb shell settings put global hidden_api_policy 1 || true
adb shell settings put global hide_error_dialogs 1 || true # "System UI isn't responding" would cover the app
adb logcat -c || true
adb install -r apks/debug.apk
adb install -r apks/test.apk
adb shell am instrument -w $app.test/androidx.test.runner.AndroidJUnitRunner | tee tests.log | head -c 6000
for picture in $(adb shell ls /data/local/tmp | tr -d '\r' | grep '\.png$'); do
  adb pull "/data/local/tmp/$picture" shots/ >/dev/null
done
if ! grep -q "^OK (" tests.log; then
  adb logcat -d | grep -E "AndroidRuntime|TestRunner|ResetBell" | tail -40
  exit 1
fi

echo "--- the release build"
adb uninstall $app >/dev/null 2>&1 || true
adb install -r apks/release.apk
adb logcat -c || true
screen() { adb shell "rm -f /sdcard/screen.xml; uiautomator dump /sdcard/screen.xml" >/dev/null 2>&1; adb shell cat /sdcard/screen.xml > screen.xml; }
for start in 1 2 3 4 5; do
  adb shell pm clear $app >/dev/null
  adb shell pm grant $app android.permission.POST_NOTIFICATIONS 2>/dev/null || true
  adb shell am start -W -n $app/.MainActivity | grep -E "Status|TotalTime"
  began=$(date +%s)
  until screen && grep -o "Checked [^\"]*trackers" screen.xml; do
    if [ $(($(date +%s) - began)) -gt 60 ]; then
      grep -oE ' text="[^"]+"' screen.xml || cat screen.xml
      adb shell screencap -p /data/local/tmp/failed-release.png
      adb pull /data/local/tmp/failed-release.png shots/ >/dev/null
      adb logcat -d | grep -iE "resetbell|AndroidRuntime|ANR" | tail -30
      exit 1
    fi
    # It is below the cards, which can fill more than one screen.
    if grep -q "Read the announcement" screen.xml; then adb shell input swipe 500 1500 500 300; fi
    sleep 1
  done
  echo "start $start: shown after $(($(date +%s) - began)) s"
done
adb shell input keyevent HOME
line=$(adb shell dumpsys jobscheduler | grep -E "JOB [^ ]*/[0-9]+:.*$app" | head -1)
echo "background job: $line"
job=$(echo "$line" | sed -E 's|.*JOB [^ ]*/([0-9]+):.*|\1|')
test -n "$job" || { adb shell dumpsys jobscheduler | grep "$app" | head -20; exit 1; }
# Since Android 14, WorkManager keeps its jobs in a namespace.
space=
case "$line" in *androidx.work.systemjobscheduler*) space="-n androidx.work.systemjobscheduler" ;; esac
adb shell cmd jobscheduler run -f $space $app "$job"
sleep 6
adb logcat -d | grep -E "WM-" | tail -5
adb logcat -d | grep -qE "WM-.*(executed on JobScheduler|SUCCESS)"
if adb logcat -d | grep -E "FATAL EXCEPTION|UnsatisfiedLinkError"; then exit 1; fi
adb shell dumpsys meminfo $app | grep -E "TOTAL PSS|TOTAL:" || true
