#!/usr/bin/env bash
# Build (first run) and open the agentrec control panel on this X11 desktop.
set -euo pipefail
cd "$(dirname "$0")/.."
export DISPLAY="${DISPLAY:-:12}"
# TEMPORARY precaution: WebKitGTK's DMA-BUF renderer can leave Tauri windows blank without a GPU.
export WEBKIT_DISABLE_DMABUF_RENDERER=1
export AGENTREC_REPO="$PWD"
cargo build --release -p agentrec-app -p agentrec-cli
mkdir -p "$HOME/.local/bin"
ln -sf "$PWD/target/release/agentrec" "$HOME/.local/bin/agentrec"
lib="${AGENTREC_LIBRARY:-$HOME/Recordings/agentrec}"
mkdir -p "$lib"
for b in fixtures/bundles/*.agentrec; do
  [ -e "$lib/fixture-$(basename "$b")" ] || cp -r "$b" "$lib/fixture-$(basename "$b")"
done
exec target/release/agentrec-app "$@"
