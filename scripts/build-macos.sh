#!/usr/bin/env bash
set -euo pipefail

ROOT="$(cd "$(dirname "$0")/.." && pwd)"
DIST="$ROOT/dist"
mkdir -p "$DIST"

echo "==> Building isolated worker (residue-worker)"
cargo build --release --package residue-worker

echo "==> Building frontend"
(cd "$ROOT/app" && npm run build)

echo "==> Building macOS Tauri app bundle"
(cd "$ROOT/app" && npx tauri build --config src-tauri/tauri.macos.conf.json -- --features real)

echo "==> Copying macOS bundle outputs to dist/"
BUNDLE_DIR="$ROOT/target/release/bundle"
if [ -d "$BUNDLE_DIR/macos" ]; then
  rm -rf "$DIST/Residue.app"
  cp -R "$BUNDLE_DIR/macos/Residue.app" "$DIST/Residue.app"
fi
if [ -d "$BUNDLE_DIR/dmg" ]; then
  cp -f "$BUNDLE_DIR/dmg/"*.dmg "$DIST/" || true
fi

# Bundle residue-worker inside Residue.app/Contents/MacOS so the app finds it next to its executable.
if [ -d "$DIST/Residue.app/Contents/MacOS" ] && [ -f "$ROOT/target/release/residue-worker" ]; then
  cp -f "$ROOT/target/release/residue-worker" "$DIST/Residue.app/Contents/MacOS/residue-worker"
  chmod +x "$DIST/Residue.app/Contents/MacOS/residue-worker"
fi

echo "==> Done! Output in $DIST"
