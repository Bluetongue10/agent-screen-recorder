#!/usr/bin/env bash
# Play the two-voice fixture call into the `speakers` sink, as a meeting app would.
set -euo pipefail
cd "$(dirname "$0")/.."
sink="${1:-speakers}"
exec paplay --device="$sink" fixtures/audio/call-2spk.wav
