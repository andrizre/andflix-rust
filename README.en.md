# Andflix (Rust Native)

A personal movie & series streaming app in **full native Rust** — [Slint](https://slint.dev) UI,
no web/Tauri — for **Linux** and **Android**, with two sources selectable in-app:

| Source | Catalog/Detail/Search | Streaming |
|---|---|---|
| **MovieBox** | moviebox-fastapi (`/home`, `/search`, `/item_details`, `/recommend`, `/trending`) | DASH `.mpd` via `/get_stream`, local proxy |
| **LokLok** | signed api.loklok.fun (guest catalog via home → rank → screen/list) | HLS `.m3u8` via `/media/pc/getPlayInfo`, local proxy |

No fake catalog data or videos — all posters, metadata, subtitles, and streams come
from the two APIs above.

## Features

- Simaru-style home: left icon rail (desktop) / bottom nav (mobile), hero carousel,
  horizontal catalog rows, 2:3 poster cards, yellow IMDb badge, **MovieBox | LokLok** switcher.
- Search, Trending (Top 10), Library (Continue Watching, My List, History).
- Movie/series detail: backdrop, synopsis, facts, episode grid, recommendations.
- Player: real streams through a local Rust proxy (DASH manifest/HLS playlist rewriting),
  quality selection (LokLok HD/FD + 1080P/720P/540P labels), subtitles (SRT→VTT),
  "Preview sumber" pill when a basic LokLok account limits duration.
- Settings: LokLok account, source status, default quality/subtitle, autoplay next
  episode, remember position, clear local data.
- Local JSON data (favorites, history, preferences, deviceId, LokLok session), provider-tagged.

## LokLok account

LokLok catalog/detail/search work as guest. **Playback requires login** (the server
returns `A0230` for guests). Log in under **Settings → Akun LokLok** with your own
account. The password is never stored — only the session token stays on the device.
No `.env` file and no embedded credentials.

## Running (Linux)

Install the `.deb` / `.rpm` / `.pkg.tar.zst` from Releases, or run the tarball.
Playback uses a native player from PATH:

- **mpv** (recommended): `sudo apt install mpv` / `sudo dnf install mpv` / `sudo pacman -S mpv`
- fallback: **ffplay** from the ffmpeg package.

Without either, catalog browsing still works and the player shows a clear message.

## Android

Install the APK from Releases (arm64, Android 8/API 26+). Video plays **inside
the app** with AndroidX Media3/ExoPlayer (Apache-2.0, see `NOTICE`): MovieBox
DASH, LokLok HLS, WebVTT subtitles, play/pause/seek/speed controls, landscape
fullscreen, Picture-in-Picture, audio focus, auto-resume, and saved positions for Continue Watching. The login session is excluded from Android backup/transfer (`allowBackup=false`). An "External Player"
button remains as fallback (e.g. devices without a hardware HEVC decoder).

## Building from source

```bash
cargo build --release -p andflix        # Linux
cargo test -p andflix-core              # core unit tests
cargo run -p andflix-core --example probe   # live guest probe of both providers
bash packaging/build-packages.sh        # .deb/.rpm/.pkg.tar.zst/tar.gz into dist/
```

Android: `./build-android.sh` (cargo builds the aarch64 `.so`, Gradle wraps
MainActivity + Media3). Needs NDK r30, JDK 17, Android SDK 36. See
`android/README.md`.

## Not yet verified

- LokLok login + playback with a real account (owner-device verification).
- Real Android devices, Wayland, and real GPUs (VM tests use Xvfb/software).
- MovieBox HEVC depends on the device's native player (mpv usually handles it).
- Position is read back from the embedded Android player and mpv IPC on Linux; external ffplay is not.
- MovieBox subtitles depend on source availability (wrapper + mobile API fallback).

## License

MIT. Andflix is a personal client; content and trademarks belong to their providers.
