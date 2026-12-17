#!/usr/bin/env bash
# Install and open agentrec on macOS 13+.
#
#   scripts/run-macos.sh                 download the newest CI .dmg for this branch (needs gh)
#   scripts/run-macos.sh --dmg FILE.dmg  install from a .dmg you already have
#   scripts/run-macos.sh --source        build from source (Xcode Command Line Tools, Homebrew)
#
# The app goes to ~/Applications/agentrec.app. --source also links the CLI to ~/.local/bin/agentrec.
set -euo pipefail
cd "$(dirname "$0")/.."
repo=Bluetongue10/agent-screen-recorder
branch=$(git rev-parse --abbrev-ref HEAD 2>/dev/null || echo build/macos)
dest="$HOME/Applications/agentrec.app"

[ "$(uname -s)" = Darwin ] || { echo "run-macos.sh is for macOS. On Linux use scripts/run-linux.sh." >&2; exit 1; }
command -v ffmpeg >/dev/null || { echo "agentrec needs ffmpeg: brew install ffmpeg" >&2; exit 1; }

install_app() {
  mkdir -p "$HOME/Applications"
  rm -rf "$dest"
  ditto "$1" "$dest"
  # Builds from CI are ad-hoc signed, not notarized. Without this, Gatekeeper refuses to open them.
  xattr -dr com.apple.quarantine "$dest" 2>/dev/null || true
  echo "installed $dest"
}

install_dmg() {
  local mnt
  mnt=$(mktemp -d)
  hdiutil attach -nobrowse -readonly -mountpoint "$mnt" "$1" >/dev/null
  install_app "$mnt/agentrec.app"
  hdiutil detach "$mnt" >/dev/null
}

case "${1:-}" in
  --dmg)
    install_dmg "$2"
    ;;
  --source)
    xcrun --find swiftc >/dev/null || { echo "Install the Xcode Command Line Tools: xcode-select --install" >&2; exit 1; }
    command -v cmake >/dev/null || brew install cmake
    command -v cargo >/dev/null || { echo "Install Rust: https://rustup.rs" >&2; exit 1; }
    command -v npx >/dev/null || brew install node
    cargo build --release --workspace
    (cd app && npx --yes @tauri-apps/cli@2 build --bundles app)
    install_app target/release/bundle/macos/agentrec.app
    mkdir -p "$HOME/.local/bin"
    ln -sf "$PWD/target/release/agentrec" "$HOME/.local/bin/agentrec"
    ;;
  "")
    command -v gh >/dev/null || { echo "Install gh (brew install gh), or pass --dmg FILE or --source" >&2; exit 1; }
    run=$(gh run list -R "$repo" --branch "$branch" --workflow build --status success --limit 1 --json databaseId -q '.[0].databaseId')
    [ -n "$run" ] || { echo "no successful CI run on $branch yet" >&2; exit 1; }
    tmp=$(mktemp -d)
    gh run download "$run" -R "$repo" --name agentrec-macos-arm64 --dir "$tmp"
    install_dmg "$(ls "$tmp"/*.dmg | head -1)"
    ;;
  *)
    sed -n '2,8p' "$0"
    exit 1
    ;;
esac

open "$dest"
cat <<'MSG'
agentrec is open. On first run the panel lists what it still needs:
  Screen Recording  System Settings > Privacy & Security > Screen Recording, turn on agentrec, then reopen it.
  Microphone        click Allow access, or turn on agentrec under Microphone.
Recordings go to ~/Recordings/agentrec. The model downloads to ~/Library/Application Support/agentrec/models.
MSG
