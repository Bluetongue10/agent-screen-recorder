#!/usr/bin/env bash
# Headless checks for the macOS CI job. Each step logs what it proved or why it skipped.
set -euo pipefail
cd "$(dirname "$0")/.."
bin="$PWD/target/release"
out="$PWD/smoke"
rm -rf "$out"
mkdir -p "$out"
export SHOWTELL_LIBRARY="$out/library"

# Run "$@" for at most $1 seconds. On timeout, show what is still running, then fail.
watch() {
  local limit=$1 t=0
  shift
  echo "+ $*" >&2
  "$@" &
  local pid=$!
  while kill -0 "$pid" 2>/dev/null; do
    sleep 1
    t=$((t + 1))
    if [ "$t" -ge "$limit" ]; then
      echo "TIMEOUT after ${limit}s: $*"
      ps -axo pid,ppid,%cpu,etime,command | grep -E 'ffmpeg|ffprobe|showtell' | grep -v grep || true
      for p in $(pgrep -x ffmpeg) "$pid"; do
        sample "$p" 2 -file "$out/sample-$p.txt" >/dev/null 2>&1 && grep -m 25 -E '^ {0,12}[0-9]+ ' "$out/sample-$p.txt" || true
      done
      pkill -P "$pid" || true
      kill "$pid" || true
      return 124
    fi
  done
  wait "$pid"
}

failed=()
check() {
  local name=$1
  shift
  if "$@"; then echo "PASS: $name"; else echo "FAIL: $name"; failed+=("$name"); fi
}

ffmpeg -hide_banner -version | head -1
for enc in "aac" "aac -ar 48000" "aac_at"; do
  if watch 30 ffmpeg -hide_banner -loglevel error -y -i fixtures/video/demo.mp4 -vn -c:a $enc "$out/aac-test.m4a" </dev/null >/dev/null 2>&1; then
    echo "INFO: ffmpeg -c:a $enc on the 16 kHz fixture finished"
  else
    echo "INFO: ffmpeg -c:a $enc on the 16 kHz fixture did not finish in 30 s"
  fi
done

for b in fixtures/bundles/*.showtell; do
  watch 60 "$bin/showtell" validate "$b" | tee -a "$out/validate.txt"
done

import_demo() {
  watch 300 "$bin/showtell" import fixtures/video/demo.mp4 --transcript fixtures/transcripts/demo.srt --out "$out/library" | tee "$out/import.txt"
  grep -q '^ok: ' "$out/import.txt"
}
check "import of fixtures/video/demo.mp4 validates" import_demo

watch 60 "$bin/showtell-sck" info | tee "$out/sck-info.json"
if ! python3 -c 'import json,sys; sys.exit(0 if json.load(open(sys.argv[1]))["screen"] else 1)' "$out/sck-info.json"; then
  echo "SKIP: ScreenCaptureKit capture. This runner has not granted Screen Recording (screen=false in sck-info.json)."
  [ ${#failed[@]} -eq 0 ] || { echo "failed: ${failed[*]}"; exit 1; }
  exit 0
fi

record_meeting() {
  (sleep 2 && afplay fixtures/audio/call-2spk.wav) &
  local player=$!
  SHOWTELL_FAKE_MIC=fixtures/audio/narration.wav watch 900 "$bin/showtell" record --seconds 14 --meeting --resolution 720p --demo-annotations 2>&1 | tee "$out/record.txt"
  pkill -P "$player" afplay 2>/dev/null || true
  local bundle
  bundle=$(grep '^ok: ' "$out/record.txt" | sed 's/^ok: \(.*\) (.*/\1/')
  [ -n "$bundle" ] && python3 - "$bundle" <<'PY'
import json, os, subprocess, sys
b = sys.argv[1]
m = json.load(open(os.path.join(b, "manifest.json")))
t = json.load(open(os.path.join(b, "transcript.json")))
assert m["video"]["overlay"] == "composited", m["video"]
assert max(m["video"]["width"], m["video"]["height"]) <= 1280, m["video"]
assert m["video"]["width"] % 2 == 0 and m["video"]["height"] % 2 == 0, m["video"]
assert m["recorder"]["capture"].startswith("screencapturekit"), m["recorder"]
inked = [f for f in m["frames"] if f.get("clean_file")]
assert inked and all(os.path.exists(os.path.join(b, f["clean_file"])) for f in inked), m["frames"]
# Verify the coral demo box (#FF514D) was composited into video.mp4.
box = next(a for a in m["annotations"] if a["kind"] == "box")
bx, by, bw, bh = box["bbox"]
px_x, px_y = bx, by + bh // 2
w, h = m["video"]["width"], m["video"]["height"]
raw = subprocess.check_output([
    "ffmpeg", "-hide_banner", "-loglevel", "error",
    "-ss", f"{(box['t_end'] + 200) / 1000:.3f}", "-i", os.path.join(b, "video.mp4"),
    "-frames:v", "1", "-f", "rawvideo", "-pix_fmt", "rgb24", "-"
])
off = (px_y * w + px_x) * 3
r, g, b_ch = raw[off], raw[off + 1], raw[off + 2]
assert r > 180 and g < 130 and b_ch < 130, f"expected coral box at ({px_x},{px_y}) in video.mp4, got RGB=({r},{g},{b_ch})"
you = [w for w in t["words"] if w["track"] == "mic"]
assert you, "no YOU words from the fixture narration"
call = [w for w in t["words"] if w["track"] == "system"]
print("CALL words from afplay through ScreenCaptureKit:", len(call), "(informational; depends on the runner's audio device)")
print(f"PASS: ScreenCaptureKit meeting capture: {w}x{h} (720p preset), {m['duration_ms']} ms, overlay={m['video']['overlay']}, "
      f"box RGB=({r},{g},{b_ch}), {len(you)} YOU words, {len(t['words']) - len(you)} CALL words, {len(inked)} inked frames with clean copies")
PY
}
check "ScreenCaptureKit meeting capture to a validated bundle" record_meeting
cp -R "$SHOWTELL_LIBRARY/.work" "$out/work" 2>/dev/null || true
find "$out/work" -name '*.fifo' -delete 2>/dev/null || true
[ ${#failed[@]} -eq 0 ] || { echo "failed: ${failed[*]}"; exit 1; }
