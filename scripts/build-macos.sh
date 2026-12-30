#!/usr/bin/env bash
set -euo pipefail

ROOT="$(cd "$(dirname "$0")/.." && pwd)"
DIST="$ROOT/dist"
mkdir -p "$DIST"
cd "$ROOT"
export CARGO_TARGET_DIR="$ROOT/target"

echo "==> Building isolated worker (residue-worker)"
cargo build --release --package residue-worker

# Tauri includes sidecars before signing and creating both the app and DMG.
HOST_TARGET="$(rustc -vV | sed -n 's/^host: //p')"
cp "$ROOT/target/release/residue-worker" "$ROOT/target/release/residue-worker-$HOST_TARGET"

echo "==> Building macOS Tauri app bundle"
(cd "$ROOT/app" && npx tauri build --config src-tauri/tauri.macos.conf.json --config '{"bundle":{"externalBin":["../../target/release/residue-worker"]}}' -- --features real)

echo "==> Copying macOS bundle outputs to dist/"
BUNDLE_DIR="$ROOT/target/release/bundle"
if [ -d "$BUNDLE_DIR/macos" ]; then
  rm -rf "$DIST/Residue.app"
  cp -R "$BUNDLE_DIR/macos/Residue.app" "$DIST/Residue.app"
fi
if [ -d "$BUNDLE_DIR/dmg" ]; then
  cp -f "$BUNDLE_DIR/dmg/"*.dmg "$DIST/" || true
fi

echo "==> Done! Output in $DIST"
