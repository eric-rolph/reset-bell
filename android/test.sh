#!/bin/sh
# Tests in a running emulator: first the test suite, then the finished release build as a user has it.
set -eu
cd "$(dirname "$0")"
app=io.github.ericrolph.resetbell
mkdir -p shots
adb root || true # so that the time zone can be set
adb wait-for-device
adb shell setprop persist.sys.timezone America/Denver || true
adb shell settings put global hidden_api_policy 1 || true
adb logcat -c || true
code=0
gradle --no-daemon -q connectedDebugAndroidTest || code=$?
adb pull /data/local/tmp/. shots/ >/dev/null 2>&1 || true
rm -rf shots/perfd shots/lldb
python3 - <<'P'
import glob, xml.etree.ElementTree as E
for f in glob.glob('app/build/outputs/androidTest-results/**/*.xml', recursive=True):
    for t in E.parse(f).iter('testcase'):
        bad = t.find('failure') if t.find('failure') is not None else t.find('error')
        print('FAIL' if bad is not None else 'PASS', t.get('name'), t.get('time'), (bad.text or '')[:900] if bad is not None else '')
P
test $code -eq 0

echo "--- the release build"
adb uninstall $app >/dev/null 2>&1 || true
adb install -r reset-bell.apk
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
