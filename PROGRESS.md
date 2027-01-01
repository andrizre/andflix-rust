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

## v0.2.0 — perbaikan Android (screenshot Rizky 1 Jan 2027)
- [x] Layout responsif portrait (overflow Pengaturan/Populer/hero), ikon bottom nav vektor (tofu)
- [x] Thumbnail cepat terukur (prioritas hero/row awal, paralel+keep-alive, resize, cache)
- [x] Login LokLok timeout + status akhir jelas
- [x] Player embedded Android Media3/ExoPlayer 1.11.2 (overlay PlayerView, JNI posisi) + Linux mpv IPC/fallback ffplay
- [x] Rilis v0.2.0 GitHub (paket Linux + APK, keystore sama)

- v0.2.0: layout portrait responsif (412x915 teruji screenshot), ikon nav vektor+label,
  thumbnail CDN resize (antrean MovieBox 170 MB -> ~4 MB terukur), prioritas hero/kartu,
  keep-alive, cache resize 96 MB, negative cache; login timeout 20 dtk.
- Player Android embedded Media3 (APK 15 MB, versionCode 16777480, apksigner v2,
  keystore sama); Linux posisi via IPC mpv. Belum teruji: playback perangkat nyata
  Rizky (termasuk login LokLok asli), HEVC hardware HP-nya.

## v0.2.1 — perbaikan temuan audit Tinydroid (persetujuan eksekusi Rizky 1 Jan 2027)
- [x] P1 allowBackup=false + dataExtractionRules + fullBackupContent (JWT sesi tidak ikut backup/transfer), terverifikasi manifest APK
- [x] Hero backdrop terisi gambar asli (fallback poster kecil + gradien lebih ringan), screenshot portrait 412x915 + desktop
- [x] Rekomendasi LokLok gabung likeList detail + refList + endpoint like (rec judul probe 1 -> 2); cast: starList terbukti kosong dari upstream untuk judul sampel (dump_detail), parser diperluas + section Pemeran di UI
- [x] Player Android PiP + audio focus + auto-resume (onPause/onResume + posisi per episode, tidak menimpa resume); Linux mpv IPC tetap
- [x] Bahasa subtitle mengikuti preferensi (diteruskan ke Media3); WAKE_LOCK dihapus dari manifest APK
- [x] Error login/upstream Bahasa Indonesia per kode (A0400/A0230/FDLS, kode tetap disertakan)
- [x] Uji: unit test 7/7, probe live tamu kedua provider, .deb install-jalan-copot, APK apksigner v2 + sertifikat sama dengan v0.2.0 (upgrade langsung), versionCode 16777488
- [x] Rilis v0.2.1 GitHub (paket Linux + APK + SHA256SUMS + screenshot)
- Belum teruji: perangkat Android nyata Rizky (PiP/audio focus/HEVC hardware), login+playback LokLok akun asli. Tinydroid tidak jalan di container VM.
