#!/usr/bin/env bash
# Headless checks for the macOS CI job. Each step logs what it proved or why it skipped.
set -euo pipefail
cd "$(dirname "$0")/.."
bin="$PWD/target/release"
out="$PWD/smoke"
rm -rf "$out"
mkdir -p "$out"
export AGENTREC_LIBRARY="$out/library"

# Run "$@" for at most $1 seconds. On timeout, show what is still running, then fail.
watch() {
  local limit=$1 t=0
  shift
  echo "+ $*"
  "$@" &
  local pid=$!
  while kill -0 "$pid" 2>/dev/null; do
    sleep 1
    t=$((t + 1))
    if [ "$t" -ge "$limit" ]; then
      echo "TIMEOUT after ${limit}s: $*"
      ps -axo pid,ppid,etime,command | grep -E 'ffmpeg|ffprobe|agentrec' | grep -v grep || true
      pkill -P "$pid" || true
      kill "$pid" || true
      return 124
    fi
  done
  wait "$pid"
}

for b in fixtures/bundles/*.agentrec; do
  watch 60 "$bin/agentrec" validate "$b" | tee -a "$out/validate.txt"
done

watch 300 "$bin/agentrec" import fixtures/video/demo.mp4 --transcript fixtures/transcripts/demo.srt --out "$out/library" | tee "$out/import.txt"
grep -q '^ok: ' "$out/import.txt"
echo "PASS: import of fixtures/video/demo.mp4 validates"

watch 60 "$bin/agentrec-sck" info | tee "$out/sck-info.json"
if ! python3 -c 'import json,sys; sys.exit(0 if json.load(open(sys.argv[1]))["screen"] else 1)' "$out/sck-info.json"; then
  echo "SKIP: ScreenCaptureKit capture. This runner has not granted Screen Recording (screen=false in sck-info.json)."
  exit 0
fi

AGENTREC_FAKE_MIC=fixtures/audio/narration.wav watch 900 "$bin/agentrec" record --seconds 10 --meeting --demo-annotations 2>&1 | tee "$out/record.txt"
bundle=$(grep '^ok: ' "$out/record.txt" | sed 's/^ok: \(.*\) (.*/\1/')
python3 - "$bundle" <<'PY'
import json, os, sys
b = sys.argv[1]
m = json.load(open(os.path.join(b, "manifest.json")))
t = json.load(open(os.path.join(b, "transcript.json")))
assert m["video"]["overlay"] == "excluded", m["video"]
assert m["recorder"]["capture"].startswith("screencapturekit"), m["recorder"]
inked = [f for f in m["frames"] if f.get("clean_file")]
assert inked and all(os.path.exists(os.path.join(b, f["clean_file"])) for f in inked), m["frames"]
you = [w for w in t["words"] if w["track"] == "mic"]
assert you, "no YOU words from the fixture narration"
print(f"PASS: ScreenCaptureKit meeting capture: {m['video']['width']}x{m['video']['height']}, {m['duration_ms']} ms, "
      f"{len(you)} YOU words, {len(t['words']) - len(you)} CALL words, {len(inked)} inked frames with clean copies")
PY
