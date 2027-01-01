# Andflix (Rust Native)

Aplikasi streaming film & serial pribadi **full Rust native** — UI [Slint](https://slint.dev),
tanpa web/Tauri — untuk **Linux** dan **Android**, dengan dua sumber yang bisa dipilih
langsung di aplikasi:

| Sumber | Katalog/Detail/Search | Streaming |
|---|---|---|
| **MovieBox** | moviebox-fastapi (`/home`, `/search`, `/item_details`, `/recommend`, `/trending`) | DASH `.mpd` via `/get_stream`, diproksi lokal |
| **LokLok** | api.loklok.fun bertanda tangan (katalog tamu via home → rank → screen/list) | HLS `.m3u8` via `/media/pc/getPlayInfo`, diproksi lokal |

Tidak ada data katalog atau video palsu — semua poster, metadata, subtitle, dan stream
berasal dari kedua API di atas.

## Fitur

- Beranda gaya Simaru: rail ikon kiri (desktop) / navigasi bawah (mobile), hero carousel,
  baris katalog horizontal, kartu poster 2:3, badge IMDb kuning, switcher **MovieBox | LokLok**.
- Pencarian, Sedang Populer (Top 10), Library (Lanjutkan Menonton, Daftar Saya, Riwayat).
- Detail film/serial: backdrop, sinopsis, fakta, grid episode, rekomendasi.
- Player: stream asli lewat proxy lokal Rust (manifest DASH/playlist HLS ditulis ulang),
  pilihan kualitas (LokLok HD/FD + label 1080P/720P/540P), subtitle (SRT→VTT),
  pill "Preview sumber" bila akun basic LokLok membatasi durasi.
- Pengaturan: Akun LokLok, Status Sumber, kualitas/subtitle default, autoplay episode,
  ingat posisi, hapus data lokal.
- Data lokal JSON (favorit, riwayat, preferensi, deviceId, sesi LokLok) bertag provider.

## Akun LokLok

Katalog/detail/pencarian LokLok bisa dijelajahi sebagai tamu. **Playback wajib login**
(server membalas `A0230` untuk tamu). Login di **Pengaturan → Akun LokLok** dengan akun
milikmu sendiri. Password tidak disimpan — hanya token sesi yang tersimpan di perangkat.
Tidak ada file `.env` dan tidak ada kredensial tertanam.

## Menjalankan (Linux)

Pasang paket `.deb` / `.rpm` / `.pkg.tar.zst` dari Release, atau jalankan tarball-nya.
Playback memakai player native dari PATH:

- **mpv** (disarankan): `sudo apt install mpv` / `sudo dnf install mpv` / `sudo pacman -S mpv`
- cadangan: **ffplay** dari paket ffmpeg.

Tanpa keduanya aplikasi tetap bisa menjelajah katalog, dan player menampilkan pesan jelas.

## Android

Pasang APK dari Release (arm64, Android 8/API 26+). Playback membuka pemutar video
Android yang terpasang (mis. VLC/MX Player) lewat Intent dengan URL proxy lokal Andflix.

## Build dari source

```bash
cargo build --release -p andflix        # Linux
cargo test -p andflix-core              # unit test core
cargo run -p andflix-core --example probe   # probe live tamu kedua provider
bash packaging/build-packages.sh        # .deb/.rpm/.pkg.tar.zst/tar.gz ke dist/
```

Android butuh NDK r27+ (Slint menyarankan r30), target `aarch64-linux-android`,
dan `cargo-apk2` atau Gradle + cargo-ndk. Lihat `android/README.md`.

## Batas yang belum teruji

- Login + playback LokLok dengan akun asli (verifikasi di perangkat pemilik akun).
- Perangkat Android nyata, Wayland, dan GPU nyata (uji VM memakai Xvfb/software).
- Codec HEVC MovieBox bergantung player native perangkat (mpv umumnya sanggup).
- Posisi tontonan dari player eksternal tidak terbaca kembali; riwayat mencatat judul/episode.
- Subtitle MovieBox bergantung ketersediaan dari sumber (wrapper + fallback API mobile).

## Lisensi

MIT. Andflix adalah klien pribadi; konten dan merek adalah milik provider masing-masing.
