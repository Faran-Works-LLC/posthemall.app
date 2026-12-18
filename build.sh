#!/bin/bash
set -euo pipefail
cd "$(dirname "$0")"

# Use a project-local Rust installation when present.
if [[ -x "$PWD/.build/cargo/bin/cargo" && -d "$PWD/.build/rustup" ]]; then
  export CARGO_HOME="$PWD/.build/cargo" RUSTUP_HOME="$PWD/.build/rustup"
  export PATH="$CARGO_HOME/bin:$PATH"
fi
if [[ "$(uname -s)" == Darwin ]]; then
  export MACOSX_DEPLOYMENT_TARGET=13.0
elif [[ "${1:-}" == macos ]]; then
  echo "The macOS build requires a Mac." >&2
  exit 1
fi
if [[ ! -x node_modules/.bin/tauri ]]; then npm ci; fi

case "${1:-build}" in
  dev) exec npm run desktop ;;
  check|test)
    npm run build
    npm test
    cargo test --locked --release --manifest-path src-tauri/Cargo.toml --features tauri/custom-protocol
    ;;
  build|macos)
    if [[ "$(uname -s)" != Darwin ]]; then
      exec npm run package -- --ci
    fi
    bundles=app
    out=dist/tauri
    if [[ "${1:-}" == macos ]]; then
      bundles=app,dmg
      out="${2:-dist/binaries/macos}"
    fi
    npm run package -- --ci --bundles "$bundles"
    bundle=src-tauri/target/release/bundle
    app="Post Them all.app"
    codesign --verify --strict "$bundle/macos/$app"
    mkdir -p "$out"
    ditto "$bundle/macos/$app" "$out/$app"
    codesign --verify --strict "$out/$app"
    if [[ "$bundles" == app,dmg ]]; then
      node Tools/check-artifacts.mjs "$bundles"
      version=$(node -p "require('./package.json').version")
      cp "$bundle/dmg/Post Them all_${version}_"*.dmg "$out/"
    fi
    echo "Built $out/$app"
    ;;
  *) echo "Usage: ./build.sh [build|macos|dev|test|check]" >&2; exit 2 ;;
esac
