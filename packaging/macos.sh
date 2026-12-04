#!/bin/sh
set -eu
cd "$(dirname "$0")/.."
cargo build --locked --release
bundle=build/PixelPlacer.app
resources="$bundle/Contents/Resources"
mkdir -p "$bundle/Contents/MacOS" "$resources/licenses"
install -s -m 755 "${CARGO_TARGET_DIR:-target}/release/pixelplacer" "$bundle/Contents/MacOS/pixelplacer"
cp packaging/Info.plist "$bundle/Contents/Info.plist"
cp licenses/*.txt "$resources/licenses/"
cp packaging/PixelPlacer.icns "$resources/"
codesign --force --sign - "$bundle"
printf '%s\n' "$bundle"
