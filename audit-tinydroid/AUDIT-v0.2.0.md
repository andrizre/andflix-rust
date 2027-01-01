# Audit Android Andflix v0.2.0 dengan Tinydroid — 1 Jan 2027

## Tinydroid: tidak bisa jalan di VM ini (terbukti)
- Rilis resmi zhinea/tinydroid v0.11.5 Linux x86-64 diunduh ke
  `~/workspace/tools/tinydroid/`, SHA256SUMS terverifikasi OK.
- Telemetri dimatikan (`--no-stats`, sesuai docs/privacy.md).
- Perintah: `./tinydroid --serve 18080 --net --adb 15555 --no-stats --gl cpu`
- Hasil persis:
  `Tinydroid can't make sure that it is the only one on this computer:
  /dev/full is not that of the computer here. In a container it needs
  the one of the computer: docker run -v /dev/full:/dev/full ...`
- Lingkungan ini container systemd-nspawn; README/usage Tinydroid memang
  menyatakan tidak start di VM/container. Deteksinya tidak diakali.
  Jadi audit interaksi Android (install, tap, screenshot halaman,
  logcat, player Media3 di runtime Android, memori Android) TIDAK
  terlaksana lewat Tinydroid. Emulator SDK pengganti juga tidak ada:
  tidak ada system-images dan tidak ada /dev/kvm.

## Audit pengganti yang dilakukan
1. Analisis APK statis `dist/andflix-0.2.0-arm64.apk` (15 MB,
   sha256 a9a04373…242):
   - id.andflix.app, versionName 0.2.0, versionCode 16777480,
     minSdk 26, targetSdk/compileSdk 36, native arm64-v8a saja.
   - apksigner: v2 verified, 1 signer (v1/v3/v4 false).
   - Permission hanya INTERNET, ACCESS_NETWORK_STATE, WAKE_LOCK
     (dua terakhir dari manifest merge Media3).
   - usesCleartextTraffic=false + networkSecurityConfig cleartext
     hanya 127.0.0.1 (proxy lokal) — benar.
   - classes.dex 9,0 MB memuat Media3 (3057 string androidx/media3),
     MainActivity + overlay PlayerView; libandflix.so 23,4 MB
     (stripped) mengekspor android_main +
     Java_id_andflix_app_MainActivity_nativeOnPlayerEvent.
   - APK rilis tidak debuggable (benar untuk rilis; konsekuensinya
     tap/type Tinydroid memang hanya untuk build debug).
2. Unit test core: 5/5 lolos (signing LokLok cocok Python, normalisasi
   jumpAddress, rewrite DASH/HLS, SRT→VTT).
3. Probe live tamu (total 30,6 dtk untuk semua langkah):
   - MovieBox: hero 8, 16 section, detail ok (rec 20), search Avatar
     20 hasil, stream DASH HEVC durasi penuh 10.690 dtk, subtitle 0.
   - LokLok: katalog tamu 28 judul (1 section Jelajahi), detail
     26 episode definisi 1080P/720P/540P, search 2 hasil, play tamu
     ditolak A0230 dengan pesan jelas, login dummy ditolak A0400.
   - Catatan: detail LokLok probe cast=0, rec=0, tabs katalog=0.
4. Screenshot portrait 412x915 (build Linux, jendela logis mobile):
   layout tidak overflow, ikon bottom nav vektor + label tampil,
   poster row terisi. Hero backdrop pada screenshot masih hitam
   (gradien kuat / backdrop belum tampil) — perlu cek di perangkat.

## Temuan prioritas v0.2.1
P1. `android:allowBackup` tidak disetel (default true) padahal sesi
    LokLok (JWT) tersimpan plain di store.json — backup/transfer
    Android bisa ikut membawa token. Set allowBackup=false +
    dataExtractionRules, atau kecualikan store.json.
P1. Verifikasi perangkat nyata belum ada: layout edge-to-edge
    targetSdk 36 (bottom nav vs gesture bar), insets, player Media3
    overlay + DASH HEVC hardware, login LokLok asli. Tinydroid di
    komputer fisik Rizky bisa dipakai untuk ini (APK debug untuk
    tap/type, APK rilis untuk install+logcat+screenshot manual).
P2. Hero backdrop hitam pada screenshot mobile.
P2. Detail LokLok cast/rekomendasi kosong pada probe; tabs kosong.
P2. Player: tidak ada PiP/audio-focus, onPause pause tanpa resume
    otomatis, bahasa subtitle hardcoded "id".
P2. WAKE_LOCK tidak perlu (KEEP_SCREEN_ON sudah dipakai);
    extractNativeLibs=true dan dex 9 MB membuat APK 15 MB.
P2. Pesan error login upstream masih Bahasa Inggris (A0400).

## Kesimpulan
Audit Tinydroid tidak terlaksana karena batas container yang memang
dinyatakan Tinydroid sendiri. Bukti pengganti menunjukkan APK sehat
secara statis dan core kedua provider berfungsi live, tetapi
kelayakan Android nyata (layout, thumbnail di HP, player embedded)
tetap belum terverifikasi sampai diuji di perangkat/Tinydroid fisik.
Tidak ada rilis baru dari audit ini; temuan P1 di atas untuk v0.2.1.
