#!/bin/bash
set -euo pipefail
cd -P "$(dirname "$0")"
mkdir -p .build dist
flags=(-swift-version 5 -target "$(uname -m)-apple-macos14.0" -module-cache-path "$PWD/.build/SwiftModuleCache" -parse-as-library)
case "${1:-build}" in
  check) swiftc "${flags[@]}" -typecheck Sources/*.swift; exit ;;
  test) swiftc "${flags[@]}" -D TESTING Sources/*.swift Tests/*.swift -o .build/Tests; shift; .build/Tests "$@"; exit ;;
esac
app="dist/Post Them all.app"
mkdir -p "$app/Contents/MacOS" "$app/Contents/Resources"
cp Info.plist "$app/Contents/"
cp Resources/TextParser.js Resources/TextParser-Licenses.txt "$app/Contents/Resources/"
swiftc "${flags[@]}" Sources/*.swift -o "$app/Contents/MacOS/Post Them all"
cp graphics/icons/icon.icns "$app/Contents/Resources/AppIcon.icns"
cp graphics/web/fold.png "$app/Contents/Resources/"
codesign --force --sign - "$app"
codesign --verify --strict "$app"
echo "Built $PWD/$app"
