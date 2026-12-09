#!/bin/sh
# Builds PixelPlacer and stages a Linux install tree: bin/pixelplacer, the desktop entry, the hicolor
# icons, the MIME types and the third-party notices, under PREFIX (default /usr/local), inside DESTDIR
# when set. Usage: packaging/linux.sh [PREFIX]   (or PREFIX=… DESTDIR=… packaging/linux.sh)
# Set PIXELPLACER_NO_BUILD=1 to stage a binary that is already built.
set -eu
cd "$(dirname "$0")/.."
prefix="${1:-${PREFIX:-/usr/local}}"
root="${DESTDIR:-}$prefix"
id=org.pixelplacer.editor
if [ "${PIXELPLACER_NO_BUILD:-0}" != 1 ]; then
    cargo build --locked --release
fi
install -D -m 755 "${CARGO_TARGET_DIR:-target}/release/pixelplacer" "$root/bin/pixelplacer"
install -D -m 644 "packaging/linux/$id.desktop" "$root/share/applications/$id.desktop"
install -D -m 644 "packaging/linux/$id.xml" "$root/share/mime/packages/$id.xml"
for size in 16 32 48 64 128 256 512; do
    install -D -m 644 "packaging/linux/icons/${size}x${size}/$id.png" "$root/share/icons/hicolor/${size}x${size}/apps/$id.png"
done
mkdir -p "$root/share/licenses/pixelplacer"
cp licenses/*.txt "$root/share/licenses/pixelplacer/"
printf '%s\n' "$root"
