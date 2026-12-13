#!/bin/sh
# Builds the Android app: target/fcop-<version>-android.apk (arm64 phones and x86_64 for the
# emulator), signed with the Android debug key (~/.android/debug.keystore, made if missing),
# or the release key in FCOP_KEYSTORE (see below).
# Needs: the Android SDK (ANDROID_HOME, with build-tools and a platform), its NDK
# (ANDROID_NDK_HOME or the newest in $ANDROID_HOME/ndk), cargo-ndk, the Rust targets
# aarch64-linux-android and x86_64-linux-android, and a JDK (javac, keytool).
# Only arm64: ABIS=arm64-v8a tools/android-apk.sh
set -e
cd "$(dirname "$0")/.."
sdk=${ANDROID_HOME:-${ANDROID_SDK_ROOT:-"C:/Program Files (x86)/Android/android-sdk"}}
if [ -z "$ANDROID_NDK_HOME" ]; then
    ANDROID_NDK_HOME="$sdk/ndk/$(ls "$sdk/ndk" | sort -V | tail -n 1)"
    export ANDROID_NDK_HOME
fi
tools="$sdk/build-tools/$(ls "$sdk/build-tools" | sort -V | tail -n 1)"
platform="$sdk/platforms/$(ls "$sdk/platforms" | grep -E '^android-[0-9]+$' | sort -t- -k2 -n | tail -n 1)"
exe() { if [ -e "$tools/$1.exe" ]; then echo "$tools/$1.exe"; elif [ -e "$tools/$1.bat" ]; then echo "$tools/$1.bat"; else echo "$tools/$1"; fi; }

version=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -n 1)
# 0.17.0 -> 1700
code=$(echo "$version" | awk -F. '{ print $1 * 10000 + $2 * 100 + $3 }')

abis=${ABIS:-"arm64-v8a x86_64"}
targets=""
for a in $abis; do targets="$targets -t $a"; done
rm -rf android/jniLibs
(cd android && cargo ndk $targets --platform 26 -o jniLibs build --release)

out=target/android
rm -rf "$out"
mkdir -p "$out/res/mipmap" "$out/apk/lib"
# the icon: assets/fcop.ico's largest picture
cargo run -q --release --example icon -- "$out/res/mipmap/ic_launcher.png"
"$(exe aapt2)" compile --dir "$out/res" -o "$out/res.zip"
"$(exe aapt2)" link -o "$out/unaligned.apk" -I "$platform/android.jar" --manifest android/AndroidManifest.xml \
    --min-sdk-version 26 --target-sdk-version "${platform##*-}" --version-name "$version" --version-code "$code" "$out/res.zip"
# the activity's Java class (android/java: the file picker) as classes.dex
mkdir -p "$out/classes" "$out/dex"
javac -encoding UTF-8 --release 11 -nowarn -classpath "$platform/android.jar" -d "$out/classes" $(find android/java -name '*.java')
# (d8 through java: Windows' d8.bat fails on a path with spaces)
java -cp "$tools/lib/d8.jar" com.android.tools.r8.D8 --release --min-api 26 --lib "$platform/android.jar" --output "$out/dex" $(find "$out/classes" -name '*.class')
cp "$out/dex/classes.dex" "$out/apk/"
(cd "$out/apk" && "$(exe aapt)" add ../unaligned.apk classes.dex >/dev/null)
# the libraries stored, not compressed: Android maps them straight from the APK
cp -R android/jniLibs/. "$out/apk/lib/"
(cd "$out/apk" && for so in lib/*/*.so; do "$(exe aapt)" add -0 so ../unaligned.apk "$so" >/dev/null; done)
apk="target/fcop-$version-android.apk"
rm -f "$apk"
# 16 KB pages: libraries aligned for them
"$(exe zipalign)" -P 16 -f 4 "$out/unaligned.apk" "$apk"
# the release key when given (FCOP_KEYSTORE, its password in FCOP_KEYSTORE_PASS: releases,
# so that a new version installs over the last), else the debug key
if [ -n "$FCOP_KEYSTORE" ]; then
    "$(exe apksigner)" sign --ks "$FCOP_KEYSTORE" --ks-pass env:FCOP_KEYSTORE_PASS --key-pass env:FCOP_KEYSTORE_PASS "$apk"
else
    key="$HOME/.android/debug.keystore"
    if [ ! -e "$key" ]; then
        mkdir -p "$HOME/.android"
        keytool -genkeypair -keystore "$key" -storepass android -keypass android -alias androiddebugkey \
            -keyalg RSA -keysize 2048 -validity 10000 -dname "CN=Android Debug,O=Android,C=US" >/dev/null
    fi
    "$(exe apksigner)" sign --ks "$key" --ks-pass pass:android --key-pass pass:android "$apk"
fi
echo "$apk"
