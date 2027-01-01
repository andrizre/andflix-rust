# Andflix Android

APK dibangun dari crate `crates/app` (cdylib + `android_main`, Slint
`backend-android-activity-06`, NativeActivity).

Syarat:
- Rust target `aarch64-linux-android`
- Android SDK (platform 35/36, build-tools) + NDK r30
- `ANDROID_HOME`, `ANDROID_NDK_ROOT`, `JAVA_HOME` (JDK 17)

Build dengan cargo-apk2:

```bash
cargo install cargo-apk2
export ANDROID_HOME=$HOME/workspace/tools/android-sdk
export ANDROID_NDK_ROOT=$ANDROID_HOME/ndk/30.0.0
cargo apk2 build --release --target aarch64-linux-android -p andflix --lib
```

Metadata APK (package `id.andflix.app`, minSdk 26, targetSdk 35) ada di
`crates/app/Cargo.toml` bagian `[package.metadata.android]`.
Signing release memakai keystore khusus Andflix di luar repo
(`~/workspace/tools/andflix-signing/`), tidak pernah di-commit.

Playback Android membuka pemutar eksternal via Intent ACTION_VIEW dengan
URL proxy lokal Andflix (server HTTP 127.0.0.1 di dalam aplikasi).
