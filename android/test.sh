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
adb logcat -c || true
adb install -r apks/debug.apk
adb install -r apks/test.apk
adb shell am instrument -w $app.test/androidx.test.runner.AndroidJUnitRunner | tee tests.log | head -c 6000
for name in 0-notification 1-latest 2-history 3-settings 4-dark 5-large-text failed; do
  adb pull /data/local/tmp/$name.png shots/ >/dev/null 2>&1 || true
done
if ! grep -q "^OK (" tests.log; then
  adb logcat -d | grep -E "AndroidRuntime|TestRunner|ResetBell" | tail -40
  exit 1
fi

echo "--- the release build"
adb uninstall $app >/dev/null 2>&1 || true
adb install -r apks/release.apk
adb shell pm grant $app android.permission.POST_NOTIFICATIONS 2>/dev/null || true
adb logcat -c || true
adb shell am start -W -n $app/.MainActivity | grep -E "Status|TotalTime"
sleep 12
adb shell uiautomator dump /sdcard/screen.xml >/dev/null
adb shell cat /sdcard/screen.xml > screen.xml
grep -o "Checked [^\"]*trackers" screen.xml
adb shell input keyevent HOME
job=$(adb shell dumpsys jobscheduler | grep -oE "JOB #u0a[0-9]+/[0-9]+.*$app" | head -1 | grep -oE "/[0-9]+" | head -1 | tr -d /)
echo "background job: $job"
test -n "$job"
adb shell cmd jobscheduler run -f $app "$job"
sleep 6
adb logcat -d | grep -E "WM-|AndroidRuntime|FATAL" | tail -5 || true
if adb logcat -d | grep -E "FATAL EXCEPTION|UnsatisfiedLinkError"; then exit 1; fi
adb shell dumpsys meminfo $app | grep -E "TOTAL PSS|TOTAL:" || true
