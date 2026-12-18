#!/bin/bash
# Run on macOS with the project dependencies installed.
set -euo pipefail
cd -P "$(dirname "$0")/.."
mkdir -p .build
swift -module-cache-path "$PWD/.build/SwiftModuleCache" Tools/Icon.swift
assets=graphics
setdir="$assets/AppIcon.iconset"
iconutil -c icns "$setdir" -o "$assets/icons/icon.icns"
for size in 32x32 128x128 128x128@2x; do
  cp "$setdir/icon_$size.png" "$assets/icons/$size.png"
done
# Use Tauri for a multi-resolution Windows ICO.
node_modules/.bin/tauri icon "$setdir/icon_512x512@2x.png" -o .build/fold-icons
cp .build/fold-icons/icon.ico "$assets/icons/icon.ico"
