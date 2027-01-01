#!/usr/bin/env bash
# Bangun paket Linux Andflix dari target/release/andflix
set -euo pipefail
cd "$(dirname "$0")/.."
VERSION="${VERSION:-0.1.0}"
BIN="target/release/andflix"
[ -x "$BIN" ] || { echo "binary belum ada: $BIN (cargo build --release -p andflix)"; exit 1; }
mkdir -p dist
STAGE="$(mktemp -d)"
trap 'rm -rf "$STAGE"' EXIT
ROOT="$STAGE/root"
install -Dm755 "$BIN" "$ROOT/usr/bin/andflix"
install -Dm644 packaging/andflix.desktop "$ROOT/usr/share/applications/andflix.desktop"
install -Dm644 packaging/icons/andflix.svg "$ROOT/usr/share/icons/hicolor/scalable/apps/andflix.svg"
for size in 64 128 256 512; do
  mkdir -p "$ROOT/usr/share/icons/hicolor/${size}x${size}/apps"
  rsvg-convert -w $size -h $size packaging/icons/andflix.svg -o "$ROOT/usr/share/icons/hicolor/${size}x${size}/apps/andflix.png"
done
install -Dm644 README.md "$ROOT/usr/share/doc/andflix/README.md"
install -Dm644 README.en.md "$ROOT/usr/share/doc/andflix/README.en.md"
SIZE_KB=$(du -sk "$ROOT" | cut -f1)

# ---------- .deb ----------
mkdir -p "$STAGE/deb/DEBIAN"
cp -a "$ROOT/usr" "$STAGE/deb/"
cat > "$STAGE/deb/DEBIAN/control" <<EOF
Package: andflix
Version: $VERSION
Section: video
Priority: optional
Architecture: amd64
Maintainer: Rizky (andrizre)
Installed-Size: $SIZE_KB
Depends: libc6, libgcc-s1, libfontconfig1, libxkbcommon0, libwayland-client0, libx11-6
Recommends: mpv | ffmpeg
Description: Andflix — streaming pribadi native Rust (MovieBox + LokLok)
 Aplikasi desktop native Rust + Slint untuk katalog, pencarian, detail,
 dan pemutaran film/serial dari MovieBox dan LokLok. Playback memakai
 mpv (disarankan) atau ffplay dari PATH lewat proxy lokal.
EOF
chmod 755 "$STAGE/deb/DEBIAN" "$STAGE/deb"
dpkg-deb --build --root-owner-group "$STAGE/deb" "dist/andflix_${VERSION}_amd64.deb"

# ---------- .rpm ----------
mkdir -p "$STAGE/rpmbuild"/{BUILD,RPMS,SOURCES,SPECS,SRPMS}
tar -czf "$STAGE/rpmbuild/SOURCES/andflix-root.tar.gz" -C "$ROOT" usr
cat > "$STAGE/rpmbuild/SPECS/andflix.spec" <<EOF
Name: andflix
Version: $VERSION
Release: 1%{?dist}
Summary: Andflix — streaming pribadi native Rust (MovieBox + LokLok)
License: MIT
BuildArch: x86_64
Requires: fontconfig, libxkbcommon, wayland, libX11
Recommends: mpv
%description
Aplikasi desktop native Rust + Slint untuk katalog, pencarian, detail,
dan pemutaran film/serial dari MovieBox dan LokLok. Playback memakai
mpv (disarankan) atau ffplay dari PATH lewat proxy lokal.
%prep
%setup -q -n usr
%install
mkdir -p %{buildroot}
cp -a ../usr %{buildroot}/
%files
/usr/bin/andflix
/usr/share/applications/andflix.desktop
/usr/share/icons/hicolor/scalable/apps/andflix.svg
/usr/share/icons/hicolor/64x64/apps/andflix.png
/usr/share/icons/hicolor/128x128/apps/andflix.png
/usr/share/icons/hicolor/256x256/apps/andflix.png
/usr/share/icons/hicolor/512x512/apps/andflix.png
/usr/share/doc/andflix/README.md
/usr/share/doc/andflix/README.en.md
EOF
# %setup -n usr mengharapkan folder usr di dalam tarball; sesuaikan struktur
mkdir -p "$STAGE/rpmsrc/usr"
cp -a "$ROOT/usr/." "$STAGE/rpmsrc/usr/"
tar -czf "$STAGE/rpmbuild/SOURCES/andflix-root.tar.gz" -C "$STAGE/rpmsrc" usr
sed -i 's|Source0:.*||' "$STAGE/rpmbuild/SPECS/andflix.spec"
grep -q '^Source0:' "$STAGE/rpmbuild/SPECS/andflix.spec" || \
  sed -i "s|^License:.*|&\nSource0: andflix-root.tar.gz|" "$STAGE/rpmbuild/SPECS/andflix.spec"
rpmbuild --define "_topdir $STAGE/rpmbuild" -bb "$STAGE/rpmbuild/SPECS/andflix.spec" >/dev/null
cp "$STAGE"/rpmbuild/RPMS/x86_64/andflix-*.rpm "dist/andflix-${VERSION}-1.x86_64.rpm"

# ---------- .pkg.tar.zst (Arch) ----------
PKG="$STAGE/archpkg"
mkdir -p "$PKG"
cp -a "$ROOT/usr" "$PKG/"
cat > "$PKG/.PKGINFO" <<EOF
pkgname = andflix
pkgbase = andflix
pkgver = $VERSION-1
pkgdesc = Andflix — streaming pribadi native Rust (MovieBox + LokLok)
url = https://github.com/andrizre/andflix-rust
builddate = $(date +%s)
packager = Rizky (andrizre)
size = $((SIZE_KB * 1024))
arch = x86_64
license = MIT
depend = fontconfig
depend = libxkbcommon
depend = wayland
depend = libx11
optdepend = mpv: pemutar video yang disarankan
optdepend = ffmpeg: pemutar cadangan ffplay
EOF
tar --zstd -cf "dist/andflix-${VERSION}-1-x86_64.pkg.tar.zst" -C "$PKG" .PKGINFO usr

# ---------- tar.gz ----------
tar -czf "dist/andflix-${VERSION}-linux-x86_64.tar.gz" -C "$ROOT" usr

ls -lh dist/
