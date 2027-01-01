# Andflix Android

APK dibangun Gradle membungkus `libandflix.so` (Rust + Slint,
`backend-android-activity-06`). `MainActivity` (Java) adalah subclass
`NativeActivity`: surface Slint tetap di bawah, overlay `PlayerView`
AndroidX Media3/ExoPlayer 1.11.2 (Apache-2.0, lihat `../NOTICE`) tampil di
atasnya saat memutar — DASH/HLS/MP4 + subtitle WebVTT dari proxy lokal Rust,
kontrol bawaan PlayerView, landscape fullscreen, posisi dilaporkan ke Rust
via JNI untuk Lanjutkan Menonton. Fallback Intent pemutar eksternal tetap ada.

Syarat: Rust target `aarch64-linux-android`, Android SDK 36 + build-tools
36.1.0, NDK r30, JDK 17, Gradle 8.14.3.

```bash
./build-android.sh
# signing release (keystore di luar repo):
ANDFLIX_KEYSTORE=/path/andflix.keystore ANDFLIX_KEYSTORE_PASSWORD=... \
ANDFLIX_KEY_ALIAS=andflix ./build-android.sh
```

Package `id.andflix.app`, minSdk 26, targetSdk 36, arm64. Cleartext hanya
diizinkan ke 127.0.0.1 (proxy lokal) via network security config.
