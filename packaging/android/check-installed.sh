#!/usr/bin/env bash
set -euo pipefail
package=com.github.flxzt.rnote
results=android-test-results
mkdir -p "$results"
trap 'adb logcat -d > "$results/logcat.txt"; adb shell dumpsys activity activities > "$results/activities.txt"; adb exec-out screencap -p > "$results/screen.png"' EXIT
adb install -r android-dist/Rnote-x86_64.apk
adb shell wm size 1280x1800
adb shell wm density 220
adb shell mkdir -p /sdcard/Documents /sdcard/Download
adb logcat -c
adb shell am start -W -n "$package/org.gtk.android.ToplevelActivity"
for attempt in $(seq 1 45); do
  if adb logcat -d -s 'Rnote:I' | grep -q 'Notebook window mapped'; then break; fi
  sleep 2
done
adb logcat -d -s 'Rnote:I' | grep 'Notebook window mapped'
adb shell pidof "$package"
adb exec-out screencap -p > "$results/notebook.png"

# Run the same feature algorithms the installed Android app uses on the
# emulator's CPU. These small binaries have no GTK or display dependency.
rust_target=x86_64-linux-android
linker="$ANDROID_NDK_HOME/toolchains/llvm/prebuilt/linux-x86_64/bin/${rust_target}31-clang"
for src in build-aux/page-indicator-tests.rs build-aux/touch-coast-tests.rs \
    crates/rnote-ui/src/canvaswrapper/rotationsnap.rs crates/rnote-engine/src/pens/brush/recognize.rs; do
  name=$(basename "$src" .rs)
  rustc --edition 2024 --test --target "$rust_target" -C "linker=$linker" "$src" -o "$RUNNER_TEMP/$name"
  adb push "$RUNNER_TEMP/$name" "/data/local/tmp/$name"
  adb shell chmod 755 "/data/local/tmp/$name"
  adb shell "/data/local/tmp/$name" | tee "$results/$name.txt"
done

gesture_dir="$RUNNER_TEMP/rnote-gestures"
platform="$ANDROID_HOME/platforms/android-36/android.jar"
mkdir -p "$gesture_dir"
javac --release 8 -classpath "$platform" -d "$gesture_dir" packaging/android/NotebookGestureTest.java
"$ANDROID_HOME/build-tools/36.0.0/d8" --lib "$platform" --min-api 31 \
  --output "$gesture_dir/gestures.jar" "$gesture_dir/NotebookGestureTest.class"
adb push "$gesture_dir/gestures.jar" /data/local/tmp/rnote-gestures.jar
adb shell chmod 444 /data/local/tmp/rnote-gestures.jar
python3 packaging/android/test-notebook.py
