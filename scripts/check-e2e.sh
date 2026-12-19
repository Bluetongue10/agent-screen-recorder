#!/usr/bin/env bash
# End-to-end check of a real recording on $DISPLAY, from the Space chord to a
# validated bundle in Review. Launches the release app itself.
#   scripts/check-e2e.sh walkthrough   # narration, a box, an arrow, a mark, a pause
#   scripts/check-e2e.sh meeting       # same, plus the fixture call into `speakers`
#   SHOWTELL_FAKE_MIC= scripts/check-e2e.sh meeting   # call only; the mic is the real (silent) null source
# Output: build-review/e2e-<mode>-evidence.txt and e2e-<mode>-*.png
set -euo pipefail
cd "$(dirname "$0")/.."
mode="${1:-walkthrough}"
export DISPLAY="${DISPLAY:-:12}" WEBKIT_DISABLE_DMABUF_RENDERER=1 SHOWTELL_REPO="$PWD"
export SHOWTELL_FAKE_MIC="${SHOWTELL_FAKE_MIC-fixtures/audio/narration.wav}"
fake="$SHOWTELL_FAKE_MIC"; [ -n "$fake" ] || unset SHOWTELL_FAKE_MIC
lib="${SHOWTELL_LIBRARY:-$HOME/Recordings/showtell}"
dir="${SHOWTELL_EVIDENCE:-build-review}"
mkdir -p "$dir" "$lib"
out="$dir/e2e-$mode-evidence.txt"
showtell=target/release/showtell
shot() { ffmpeg -loglevel error -y -f x11grab -video_size 1920x1200 -i "$DISPLAY" -frames:v 1 -update 1 "$dir/$1.png"; }
panel_shot() {
  local geo; geo=$(xdotool search --name '^showtell$' getwindowgeometry --shell | tail -n +2 | head -3 | tr '\n' ' ')
  eval "$geo"
  ffmpeg -loglevel error -y -f x11grab -video_size 1280x800 -i "$DISPLAY+$X,$Y" -frames:v 1 -update 1 "$dir/$1.png"
}

live=false; [ "$mode" = meeting ] && live=true
if pgrep -x showtell-app >/dev/null; then echo 'Close the running showtell app before this check.' >&2; exit 1; fi
XDG_CONFIG_HOME="$(mktemp -d)"
export XDG_CONFIG_HOME
mkdir -p "$XDG_CONFIG_HOME/showtell"
echo "{\"mode\":\"$mode\",\"system_audio\":$live,\"live\":$live,\"overlay_layout\":\"side\"}" > "$XDG_CONFIG_HOME/showtell/settings.json"
target/release/showtell-app > "$XDG_CONFIG_HOME/app.log" 2>&1 &
app=$!
cleanup() {
  kill "$app" ${call:-} 2>/dev/null || true
  wait "$app" || true
}
trap cleanup EXIT
for i in $(seq 1 40); do $showtell panel >/dev/null 2>&1 && break; sleep 0.5; done
sleep 4
before=$(ls -d "$lib"/*.showtell 2>/dev/null | sort || true)

{
echo "# showtell end-to-end check, mode=$mode, $(date)"
clock0="$(date +%s.%N) $(cut -d' ' -f1 /proc/uptime)"
if [ -n "$fake" ]; then echo "SHOWTELL_FAKE_MIC=$fake (paced in real time into a FIFO that capture reads like a pulse source)"; else echo "mic: the real PulseAudio default source (the silent 'mic' null source on this machine)"; fi
xdotool key ctrl+alt+shift+space; echo "start: xdotool key ctrl+alt+shift+space"
sleep 1.2; shot "e2e-$mode-countdown"
sleep 2.3
if [ "$mode" = meeting ]; then
  timeout 75 scripts/play-fixture-call.sh &
  call=$!
fi
sleep 4
xdotool key ctrl+alt+shift+d; echo "draw: xdotool key ctrl+alt+shift+d"
sleep 2.5
xdotool search --onlyvisible --name '^showtell draw$' getwindowgeometry
xdotool search --onlyvisible --name '^showtell capsule$' getwindowgeometry
xdotool mousemove 400 300 mousedown 1 mousemove 450 320 mousemove 560 340 mousemove 612 348 mouseup 1
echo "box: drag (400,300) -> (612,348), expect bbox [400,300,212,48]"
sleep 0.4; xdotool key a; sleep 0.2
xdotool mousemove 900 700 mousedown 1 mousemove 1000 600 mousemove 1100 500 mouseup 1
echo "arrow: (900,700) -> (1100,500), expect from [900,700] to [1100,500]"
stroke() {
  xdotool key "$1" sleep .15 mousemove "$2" "$3" mousedown 1 sleep .12 mousemove "$4" "$5" sleep .12 mousemove "$6" "$7" sleep .12 mouseup 1
}
xdotool key 3
stroke p 4 4 200 137 320 95
xdotool key 2
stroke h 720 795 920 802 1120 795
stroke s 260 215 510 350 760 515
xdotool key 1
stroke b 1916 1196 1800 1080 1676 956
xdotool key c sleep .2 key ctrl+z
sleep 0.4; xdotool mousemove 1300 420; xdotool key m
echo "pointer mark: M in draw mode at (1300,420), expect at [1300,420]"
sleep 0.4; shot "e2e-$mode-draw"
xdotool key Escape; sleep 1.5
if xdotool search --onlyvisible --name '^showtell draw$' >/dev/null; then
  echo "FAIL Escape did not close draw mode"
  exit 1
fi
echo "PASS Escape closed draw mode"
xdotool key ctrl+alt+shift+m; echo "mark: xdotool key ctrl+alt+shift+m"
sleep 2
shot "e2e-$mode-active"
t_pause=$(date +%s.%N); xdotool key ctrl+alt+shift+p; sleep 1; shot "e2e-$mode-paused"; sleep 1.6; xdotool key ctrl+alt+shift+p; t_resume=$(date +%s.%N)
echo "pause chord held for $(python3 -c "print(round($t_resume-$t_pause,2))") s"
if [ "$mode" = meeting ]; then sleep 6; shot e2e-meeting-resume; sleep 10; shot e2e-meeting-call; else sleep 6; fi
xdotool key ctrl+alt+shift+space; echo "stop: xdotool key ctrl+alt+shift+space at $(date +%T)"
sleep 1.5; panel_shot "e2e-$mode-processing"
new=""
for i in $(seq 1 150); do
  after=$(ls -d "$lib"/*.showtell 2>/dev/null | sort || true)
  new=$(comm -13 <(echo "$before") <(echo "$after") | head -1)
  [ -n "$new" ] && [ -f "$new/manifest.json" ] && break
  sleep 2
done
echo "bundle ready at $(date +%T): $new"
python3 -c "w0,u0='$clock0'.split(); import time; w1=time.time(); u1=float(open('/proc/uptime').read().split()[0]); j=(w1-float(w0))-(u1-float(u0)); print(f'clock check: wall clock moved {j:+.1f} s relative to uptime during the run' + (' (JUMP: durations in this run are not trustworthy)' if abs(j) > 1 else ''))"
if [ -n "${call:-}" ]; then kill "$call" 2>/dev/null || true; fi
sleep 3; panel_shot "e2e-$mode-review"
$showtell validate "$new"
python3 - "$new" "$mode" "$fake" <<'PY'
import json, subprocess, sys, os, re
b, mode, fake = sys.argv[1], sys.argv[2], sys.argv[3]
m = json.load(open(f"{b}/manifest.json")); t = json.load(open(f"{b}/transcript.json"))
s = json.load(open(os.path.join(os.path.dirname(b), ".work", m["id"], "session.json")))
fails = []
def check(ok, msg):
    print(("PASS " if ok else "FAIL ") + msg)
    if not ok: fails.append(msg)
def probe(p):
    return float(subprocess.check_output(["ffprobe","-v","error","-show_entries","format=duration","-of","csv=p=0",p]).decode().split()[0])
segs = s["segments"]
first = [float(subprocess.check_output(["ffprobe","-v","error","-select_streams","v:0","-show_entries","packet=pts_time","-of","csv=p=0",x["files"]["video"]]).decode().split()[0]) for x in segs]
wall_ff = sum(x["stop_wall_us"]/1e6 - f for x, f in zip(segs, first))
for x in segs:
    pts = sorted(float(v) for v in subprocess.check_output(["ffprobe","-v","error","-select_streams","v:0","-show_entries","packet=pts_time","-of","csv=p=0",x["files"]["video"]]).decode().split())
    # ffmpeg's encoder warm-up leaves one gap right after the first frame; later gaps mean the machine stalled.
    gaps = [(round(b2-a2,1), round(a2-pts[0],1)) for a2,b2 in zip(pts,pts[1:]) if b2-a2 > 0.5 and a2 > pts[0]]
    print(f"{os.path.basename(x['files']['video'])}: {len(pts)} frames over {pts[-1]-pts[0]:.1f} s; stalls after the first frame (length s, at s): {gaps or 'none'}" + (" <- machine stalled; see dmesg virtio_balloon" if gaps else ""))
vid = float(subprocess.check_output(["ffprobe","-v","error","-select_streams","v:0","-show_entries","stream=duration","-of","csv=p=0",f"{b}/video.mp4"]).decode().split()[0])
fmt = probe(f"{b}/video.mp4")
check(fmt - vid <= 0.1, f"container duration {fmt:.3f} s is within 100 ms of the video stream (captions and audio end with the video)")
print(f"segments {len(segs)}, pauses {m['pauses']}, start latency per segment {[round(f - x['spawn_wall_us']/1e6, 3) for x, f in zip(segs, first)]} s")
check(abs(vid - wall_ff) <= 0.1, f"B4 video.mp4 video stream {vid:.3f} s vs wall clock minus pauses from first frame {wall_ff:.3f} s (diff {abs(vid-wall_ff)*1000:.0f} ms, limit 100)")
streams = subprocess.check_output(["ffprobe","-v","error","-show_entries","stream=codec_type,codec_name","-of","csv=p=0",f"{b}/video.mp4"]).decode().split()
print("video.mp4 streams:", streams)
def vol(p):
    e = subprocess.run(["ffmpeg","-hide_banner","-i",p,"-af","volumedetect","-f","null","-"],capture_output=True,text=True).stderr
    return float(re.search(r"mean_volume: (\S+) dB", e).group(1))
if fake:
    check(vol(f"{b}/audio/mic.wav") > -60, f"B4 audio/mic.wav mean {vol(f'{b}/audio/mic.wav')} dB")
else:
    print(f"mic.wav mean {vol(f'{b}/audio/mic.wav')} dB (silent null source; mic speech checks skipped)")
if mode == "meeting":
    check(vol(f"{b}/audio/system.wav") > -60, f"B4 audio/system.wav mean {vol(f'{b}/audio/system.wav')} dB (non-silent)")
def norm(w): return re.sub(r"[^a-z0-9']", "", w.lower())
def wer(ref, hyp):
    r=[w for w in map(norm,ref) if w]; h=[w for w in map(norm,hyp) if w]
    d=list(range(len(h)+1))
    for i in range(1,len(r)+1):
        p=d[:]; d[0]=i
        for j in range(1,len(h)+1):
            d[j]=min(p[j]+1,d[j-1]+1,p[j-1]+(r[i-1]!=h[j-1]))
    return d[len(h)]/max(1,len(r))
mic = [w["text"] for w in t["words"] if w["track"] == "mic"]
ref = open("fixtures/audio/narration.txt").read().split()
# The pause cuts ~3 s of narration, so score against the reference words the recording heard, in order.
heard = [w for w in ref if norm(w) in {norm(x) for x in mic}]
w_all = wer(ref[:len(mic)+8], mic)
print(f"mic words {len(mic)}: {' '.join(mic)}")
if fake: check(len(mic) > 10, f"B5 mic transcript has {len(mic)} words; WER vs narration.txt prefix {w_all*100:.1f}% (pause cuts some reference words, so this overcounts)")
if mode == "meeting":
    sysw = [w["text"] for w in t["words"] if w["track"] == "system"]
    print(f"system words {len(sysw)}: {' '.join(sysw[:40])} ...")
    check(len(sysw) > 10, f"B5 system transcript has {len(sysw)} words, speakers {[x['id'] for x in t['speakers']]}")
anns = {a["kind"]: a for a in m["annotations"] if a["kind"] != "mark"}
marks = [a for a in m["annotations"] if a["kind"] == "mark"]
drawings = m["annotations"]
check((m["video"]["width"],m["video"]["height"]) == (1920,1200), "full display video")
check(any(a.get("bbox") == [1676,956,240,240] for a in drawings), "bottom right square")
for style,start,end in [("pen",[4,4],[320,95]),("highlighter",[720,795],[1120,795])]:
    line = next((a for a in drawings if a.get("style")==style), None)
    check(line and line["points"][0][:2] == start and line["points"][-1][:2] == end, f"{style} endpoints {start} and {end}")
check(anns.get("spotlight",{}).get("bbox")==[260,215,500,300], "spotlight bounds")
check(len(m["pauses"]) == 1, "pause and resume")
for a in drawings:
    if "t_end" in a:
        check(0 <= a["t_start"] <= a["t_end"] <= a["t_cleared"] <= m["duration_ms"], f"{a['id']} interval {a['t_start']}..{a['t_end']}, cleared at {a['t_cleared']}")
box = next((a for a in drawings if a["kind"] == "box"), None); arrow = anns.get("arrow")
check(box is not None and max(abs(x-y) for x,y in zip(box["bbox"],[400,300,212,48])) <= 2, f"B6 manifest box bbox {box and box['bbox']} vs [400,300,212,48]")
check(arrow is not None and arrow["from"] == [900,700] and arrow["to"] == [1100,500], f"B6 manifest arrow from {arrow and arrow['from']} to {arrow and arrow['to']}")
check(any(mk.get("at") == [1300,420] for mk in marks), f"B6 pointer mark at {[mk.get('at') for mk in marks]} includes [1300,420]")
check(len(marks) >= 2, f"marks in manifest: {[(mk['id'], mk['t'], mk.get('at')) for mk in marks]}")
check(box is not None and box["t_cleared"] is not None, f"freeze-and-mark: box t_cleared {box and box['t_cleared']} set when draw mode ended")
frames = m["frames"]
in_frames = {a for f in frames for a in f["annotations"]}
ann_ids = [a["id"] for a in m["annotations"]]
for a in drawings:
    if a["kind"] == "mark":
        check(any(a["id"] in f["annotations"] and f["t"] == a["t"] for f in frames), f"key frame at {a['id']} time")
    else:
        check(any(a["id"] in f["annotations"] and a["t_end"] <= f["t"] < a["t_cleared"] for f in frames), f"{a['id']} in a frame before clear")
check(all(i in in_frames for i in ann_ids) and m.get("contact_sheet"), f"B5 every annotation and mark is in a key frame: {[(f['id'], f['t'], f['reason'], f['annotations']) for f in frames]}, contact sheet {m.get('contact_sheet')}")
lat = os.path.join(os.path.dirname(b), ".work", m["id"], "live-latency.json")
if os.path.exists(lat):
    L = json.load(open(lat)); print(f"B7 live pass committed {L['words']} words; speech-to-commit latency median {L['median_ms']} ms, p90 {L['p90_ms']} ms, max {L['max_ms']} ms")
print("RESULT:", "all checks passed" if not fails else f"{len(fails)} failed")
sys.exit(bool(fails))
PY
} 2>&1 | tee "$out"
