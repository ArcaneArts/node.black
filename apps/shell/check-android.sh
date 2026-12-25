#!/usr/bin/env bash
# Starts an app in an emulator and has it try itself. For GitHub's machines, which have room for one:
#
#   check-android.sh <app.apk> <package> <scheme> <version of Android> <folder for pictures>
#
# The page `try.html` does the work and writes to the log. This does what only another app, or a
# phone that is left alone, can do.
set -euo pipefail
apk=$1 app=$2 scheme=$3 version=$4 out=$5
mkdir -p "$out"
sdk=$ANDROID_HOME
image="system-images;android-$version;google_apis;x86_64"

# Lets us use the processor's own way to run another system. Without it an emulator takes minutes for seconds.
sudo chmod 666 /dev/kvm
yes 2>/dev/null | "$sdk/cmdline-tools/latest/bin/sdkmanager" --install "$image" emulator platform-tools > /dev/null || true
echo no | "$sdk/cmdline-tools/latest/bin/avdmanager" create avd --force --name try --package "$image" --device pixel_7 > /dev/null
export ANDROID_AVD_HOME=${ANDROID_AVD_HOME:-$HOME/.android/avd}
[ -d "$ANDROID_AVD_HOME/try.avd" ] || export ANDROID_AVD_HOME=$HOME/.config/.android/avd
"$sdk/emulator/emulator" -avd try -no-window -no-audio -no-snapshot -no-boot-anim -gpu swiftshader_indirect -memory 4096 -cores 4 -partition-size 6144 > "$out/emulator.txt" 2>&1 &
emulator=$!
export PATH="$sdk/platform-tools:$PATH"
# Something that answers like a server.
node -e 'require("http").createServer((_, a) => a.setHeader("content-type", "application/json").end(`{"node_black":{"speaks":1,"since":1},"name":"Tidewater"}`)).listen(4790)' &
# Gone for good before this ends, because the next one may follow at once.
trap 'adb emu kill > /dev/null 2>&1 || true; timeout 60 tail --pid=$emulator -f /dev/null || true; kill $(jobs -p) 2> /dev/null || true; sleep 2' EXIT

until_true() { # <seconds> <what for> <command…>
  local left=$1 what=$2; shift 2
  until "$@" > /dev/null 2>&1; do
    left=$((left - 1)); [ "$left" -gt 0 ] || { echo "WRONG gave up waiting for $what"; return 1; }
    sleep 1
  done
}
booted() { [ "$(adb shell getprop sys.boot_completed | tr -d '\r')" = 1 ]; }
from=1
log() { tail -n "+$from" "$out/log.txt" | sed -nE 's/.*RustStdoutStderr: ((try|lists): .*)/\1/p'; }
says() { log | grep -q "$1"; }
picture() { adb exec-out screencap -p > "$out/$1.png"; }
come() { adb shell am start -W -a android.intent.action.VIEW -d "'$scheme:$1'" -p "$app" > /dev/null; }

adb wait-for-device
until_true 240 "the phone to start" booted
until_true 60 "the phone to take apps" adb shell pm path android
adb logcat -c; adb logcat > "$out/log.txt" &
adb shell settings put secure show_ime_with_hard_keyboard 1
# -g also allows notices, which a person would be asked about.
until_true 60 "the phone to install it" adb install -g "$apk"

wrong=0
come '/try?all&server=10.0.2.2:4790'
until_true 90 "the page to finish" says 'try: done' || wrong=1
picture try

# The keyboard. The page says itself whether its field is still in sight.
# A web view says what is on the page only after it was asked once.
field() {
  adb shell uiautomator dump /sdcard/page.xml && at=$(adb shell cat /sdcard/page.xml | grep -oE 'class="android.widget.EditText"[^>]*' | grep -oE '\[[0-9]+,[0-9]+\]' | head -1 | tr -d '[]')
}
at=540,2200
until_true 15 "the field on the page" field || wrong=1
adb shell input tap $((${at%,*} + 90)) $((${at#*,} + 30))
until_true 30 "the keyboard" says 'above the keyboard' || wrong=1
picture keyboard
# The first Back closes the keyboard, and the second leaves the app. What comes next must not be lost.
adb shell input keyevent BACK; adb shell input keyevent BACK

# Larger text, without starting anything again.
adb shell settings put system font_scale 1.3; sleep 2; picture large
adb shell settings put system font_scale 1.0; sleep 2

# What another app shares. The first is fine, and the second is a try to get at our own files.
adb shell am start -W -a android.intent.action.SEND -t text/plain --es android.intent.extra.TEXT "'Rope, 30 m'" -p "$app" > /dev/null
until_true 20 "a shared text" says 'arrived.*Rope, 30 m' || wrong=1
adb shell am start -W -a android.intent.action.SEND -t text/plain --eu android.intent.extra.STREAM "file:///data/data/$app/files/place.json" -p "$app" > /dev/null || true
sleep 3
if says 'arrived.*place.json'; then echo "WRONG another app got one of our files"; wrong=1; fi

adb shell cmd uimode night yes; sleep 2; picture dark; adb shell cmd uimode night no

# Somebody leaves, and Android ends the app. The reminder has to come all the same.
adb shell input keyevent HOME; sleep 3
# Not while it still finishes something, so more than once.
gone() { adb shell am kill "$app"; ! adb shell pidof "$app"; }
until_true 40 "Android to end the app" gone || wrong=1
told() { adb shell dumpsys notification --noredact | grep -q 'Lunch with Dana'; }
until_true 60 "the reminder" told && echo "ok the reminder came with the app gone" || wrong=1

# The regular job, now, in a process of its own.
# `JOB #u0a216/1:`, or under a name on a newer Android: `JOB androidx.work.systemjobscheduler:u0a216/1:`
# Right after the app is gone there may be none for a moment, while it is planned again.
planned() {
  adb shell dumpsys jobscheduler "$app" > "$out/jobs.txt"
  read -r job under < <(sed -nE 's/^ *JOB (([^ :#]+):)?#?u0a[0-9]+\/([0-9]+):.*/\3 \2/p' "$out/jobs.txt") && [ -n "$job" ]
}
until_true 30 "a job in the background" planned || wrong=1
adb shell cmd jobscheduler run -f ${under:+-n "$under"} "$app" "$job" || wrong=1
sleep 6; until_true 40 "Android to end the app again" gone || wrong=1
from=$(wc -l < "$out/log.txt")
come '/try?all'
until_true 90 "the page to come back" says 'try: done' || wrong=1
log | grep 'worked in the background \[{' || { echo "WRONG no work was done in the background"; wrong=1; }

# For reading, and not for passing: these machines have no graphics card.
come '/lists'
until_true 90 "the lists" says 'lists: done' || true
picture lists
from=1; log
if grep -E "(RustStdoutStderr: try: WRONG|panicked at|AndroidRuntime: Process: $app,)" "$out/log.txt"; then wrong=1; fi
exit $wrong
