#!/usr/bin/env bash
# Build (first run) and open the showtell control panel on this X11 desktop.
set -euo pipefail
cd "$(dirname "$0")/.."
export DISPLAY="${DISPLAY:-:12}"
# TEMPORARY precaution: WebKitGTK's DMA-BUF renderer can leave Tauri windows blank without a GPU.
export WEBKIT_DISABLE_DMABUF_RENDERER=1
export SHOWTELL_REPO="$PWD"
cargo build --release -p showtell-app -p showtell-cli
mkdir -p "$HOME/.local/bin"
ln -sf "$PWD/target/release/showtell" "$HOME/.local/bin/showtell"
lib="${SHOWTELL_LIBRARY:-$HOME/Recordings/showtell}"
mkdir -p "$lib"
for b in fixtures/bundles/*.showtell; do
  [ -e "$lib/fixture-$(basename "$b")" ] || cp -r "$b" "$lib/fixture-$(basename "$b")"
done
exec target/release/showtell-app "$@"
