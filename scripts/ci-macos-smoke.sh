#!/usr/bin/env bash
# Headless checks for the macOS CI job. Each step logs what it proved or why it skipped.
set -euo pipefail
cd "$(dirname "$0")/.."
bin=target/release
out="$PWD/smoke"
rm -rf "$out"
mkdir -p "$out"
export AGENTREC_LIBRARY="$out/library"

for b in fixtures/bundles/*.agentrec; do
  "$bin/agentrec" validate "$b" | tee -a "$out/validate.txt"
done

imported=$("$bin/agentrec" import fixtures/video/demo.mp4 --transcript fixtures/transcripts/demo.srt --out "$out/library" | head -1)
echo "imported: $imported" | tee -a "$out/import.txt"
"$bin/agentrec" validate "$imported" | tee -a "$out/import.txt"
