# Andflix Rust — Progress

Pilihan Rizky 1 Jan 2027: full Rust native, UI Slint, tanpa web/Tauri. Linux + Android.
Tambahan: setelah build teruji, upload repo GitHub publik + Release (paket Linux + APK).

- [x] Baca sumber Andflix (loklok_client.py, server.py, moviebox_mobile.py, app.js normalizer/home)
- [x] Toolchain: rustc/cargo 1.100 (~/.cargo/bin), Android SDK ~/workspace/tools/android-sdk, JDK17 ~/workspace/tools/jdk/extracted, ffplay/ffmpeg ada, mpv TIDAK ada di VM
- [x] Core crate (model, LokLok signed, MovieBox, mobile caption, storage, proxy, subtitle)
- [x] Probe live tamu (MB katalog 17 section/hero 8, search Avatar 20, stream DASH hevc 10690 dtk; LokLok katalog tamu 28 item, detail 26 ep defs 1080/720/540, search 2, play tamu A0230, login dummy ditolak A0400) (katalog MB/LokLok, search, detail, play A0230, stream MB)
- [x] App Slint UI (build Linux jalan, screenshot Xvfb; poster pool 6 worker) (rail/bottom nav, hero, rows, search, populer, library, settings/login, detail, player)
- [x] Player Linux (proxy lokal + mpv/ffplay eksternal) + Android (intent/native)
- [x] Packaging Linux .deb/.rpm/.pkg.tar.zst/tar.gz + SHA256SUMS, uji .deb + screenshot Xvfb
- [x] APK Android arm64 + keystore baru + apksigner
- [x] README ID+EN
- [x] GitHub repo publik andrizre/andflix-rust + Release v0.1.0 + verifikasi aset

Catatan: jangan commit keystore/.env/sesi/token/target/dist.

- NDK r30 terunduh ke ~/workspace/tools/android-sdk/ndk/30.0.0; target aarch64-linux-android terpasang. sdkmanager gagal lewat proxy (Java tunneling), NDK diunduh langsung via curl dari dl.google.com.

- Release Linux 31 MB; screenshot docs/screenshot-linux.png (hero+poster asli tampil).
- Paket dist/: .deb 11M (install/jalan/copot teruji di VM), .rpm 14M, .pkg.tar.zst 13M, tar.gz 14M.
- APK arm64 11M id.andflix.app versionCode 16777472 versionName 0.1.0 minSdk 26 targetSdk 36,
  apksigner v2+v3 verified, label+ikon Andflix, keystore baru di ~/workspace/tools/andflix-signing/ (chmod 600, di luar repo).
- Belum teruji: login+playback LokLok akun asli, perangkat Android nyata, Wayland/GPU nyata, HEVC di player perangkat.
- Repo publik https://github.com/andrizre/andflix-rust + Release v0.1.0 (7 aset terverifikasi uploaded via gh).
