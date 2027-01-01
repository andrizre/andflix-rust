#!/usr/bin/env bash
# Build APK Andflix: Rust .so (Slint) + Gradle (MainActivity + Media3/ExoPlayer).
# Env yang dipakai:
#   ANDROID_HOME / ANDROID_NDK_ROOT / JAVA_HOME
#   ANDFLIX_KEYSTORE, ANDFLIX_KEYSTORE_PASSWORD, ANDFLIX_KEY_ALIAS (signing release)
#   ANDFLIX_LOCAL_MAVEN (opsional: repo Maven lokal untuk build offline)
#   GRADLE_BIN (opsional: path binary gradle; default: gradle di PATH)
set -euo pipefail
cd "$(dirname "$0")"
export PATH="$HOME/.cargo/bin:$PATH"
: "${ANDROID_HOME:=$HOME/workspace/tools/android-sdk}"
: "${ANDROID_NDK_ROOT:=$ANDROID_HOME/ndk/30.0.0}"
: "${JAVA_HOME:=$HOME/workspace/tools/jdk/extracted}"
export ANDROID_HOME ANDROID_NDK_ROOT JAVA_HOME
NDK_BIN="$ANDROID_NDK_ROOT/toolchains/llvm/prebuilt/linux-x86_64/bin"
export CARGO_TARGET_AARCH64_LINUX_ANDROID_LINKER="$NDK_BIN/aarch64-linux-android26-clang"
export CC_aarch64_linux_android="$NDK_BIN/aarch64-linux-android26-clang"
export CXX_aarch64_linux_android="$NDK_BIN/aarch64-linux-android26-clang++"
export AR_aarch64_linux_android="$NDK_BIN/llvm-ar"
export RANLIB_aarch64_linux_android="$NDK_BIN/llvm-ranlib"

cargo build --release --target aarch64-linux-android -p andflix --lib
mkdir -p android/app/src/main/jniLibs/arm64-v8a
cp target/aarch64-linux-android/release/libandflix.so android/app/src/main/jniLibs/arm64-v8a/
echo "sdk.dir=$ANDROID_HOME" > android/local.properties

GRADLE_BIN="${GRADLE_BIN:-gradle}"
if ! command -v "$GRADLE_BIN" >/dev/null 2>&1 && [ -x "$HOME/workspace/tools/gradle/gradle-8.14.3/bin/gradle" ]; then
  GRADLE_BIN="$HOME/workspace/tools/gradle/gradle-8.14.3/bin/gradle"
fi
export GRADLE_OPTS="${GRADLE_OPTS:--Xms256m -Xmx1536m -XX:MaxMetaspaceSize=512m}"
# VM tanpa TCP antar-proses Java: Gradle Worker Daemon javac tidak bisa
# connect, jadi MainActivity dikompilasi manual ke player-bridge.jar dan
# source-nya disisihkan sesaat dari task javac Gradle.
if [ -n "${ANDFLIX_LOCAL_MAVEN:-}" ]; then
  echo "Mode offline: javac manual MainActivity -> player-bridge.jar"
  WORK="$(mktemp -d)"
  ROOT="$(pwd)"
  CP="$ANDROID_HOME/platforms/android-36/android.jar"
  for aar in "$ANDFLIX_LOCAL_MAVEN"/androidx/media3/*/1.11.2/*.aar; do
    d="$WORK/$(basename "$(dirname "$(dirname "$aar")")")"
    mkdir -p "$d" && (cd "$d" && unzip -qo "$aar" classes.jar)
    CP="$CP:$d/classes.jar"
  done
  mkdir -p android/app/libs "$WORK/classes"
  "$JAVA_HOME/bin/javac" -cp "$CP" -d "$WORK/classes" \
    android/app/src/main/java/id/andflix/app/MainActivity.java
  (cd "$WORK/classes" && "$JAVA_HOME/bin/jar" cf "$ROOT/android/app/libs/player-bridge.jar" .)
  mv android/app/src/main/java/id/andflix/app/MainActivity.java "$WORK/MainActivity.java.bak"
  trap 'mv "$WORK/MainActivity.java.bak" "$ROOT/android/app/src/main/java/id/andflix/app/MainActivity.java" 2>/dev/null || true' EXIT
fi
cd android
"$GRADLE_BIN" assembleRelease --offline --no-daemon --console=plain || \
  "$GRADLE_BIN" assembleRelease --no-daemon --console=plain
ls -lh app/build/outputs/apk/release/
