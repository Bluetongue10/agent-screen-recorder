#!/usr/bin/env bash
# End-to-end check of B4-B8 against the running app on $DISPLAY.
# Start the app first in Meeting mode with:
#   AGENTREC_FAKE_MIC=fixtures/audio/narration.wav scripts/run-linux.sh
# Output: build-review/e2e-evidence.txt
set -euo pipefail
cd "$(dirname "$0")/.."
export DISPLAY="${DISPLAY:-:12}"
lib="${AGENTREC_LIBRARY:-$HOME/Recordings/agentrec}"
out=build-review/e2e-evidence.txt
agentrec=target/release/agentrec
before=$(ls -d "$lib"/*.agentrec 2>/dev/null | sort)
shot() { ffmpeg -loglevel error -y -f x11grab -video_size 1920x1200 -i "$DISPLAY" -frames:v 1 -update 1 "build-review/$1.png"; }
now() { date +%s.%N; }

{
echo "# agentrec end-to-end check, $(date)"
t_key=$(now)
xdotool key ctrl+alt+shift+space
echo "start chord sent: xdotool key ctrl+alt+shift+space"
sleep 1.5; shot e2e-countdown
sleep 2.0
scripts/play-fixture-call.sh & player=$!
sleep 5; shot e2e-recording-meeting
xdotool key ctrl+alt+shift+d
sleep 2.5
xdotool mousemove 400 300 mousedown 1 mousemove 450 320 mousemove 560 340 mousemove 612 348 mouseup 1
echo "box drawn: xdotool drag (400,300) -> (612,348), expect bbox [400,300,212,48]"
sleep 0.5
xdotool key a; sleep 0.2
xdotool mousemove 900 700 mousedown 1 mousemove 1000 600 mousemove 1100 500 mouseup 1
echo "arrow drawn: (900,700) -> (1100,500) after pressing A"
sleep 0.3; shot e2e-draw
xdotool key Escape
sleep 1.5
$agentrec mark
sleep 2
t_pause=$(now); $agentrec pause; sleep 3; $agentrec pause; t_resume=$(now)
echo "paused via CLI for $(python3 -c "print(round($t_resume-$t_pause,3))") s"
sleep 6; shot e2e-overlay
wait $player || true
sleep 1
xdotool key ctrl+alt+shift+space
echo "stop chord sent"
sleep 2; shot e2e-processing
for i in $(seq 1 120); do
  after=$(ls -d "$lib"/*.agentrec 2>/dev/null | sort)
  new=$(comm -13 <(echo "$before") <(echo "$after") | head -1)
  [ -n "$new" ] && [ -f "$new/manifest.json" ] && break
  sleep 2
done
echo "bundle: $new"
sleep 3; shot e2e-review
$agentrec validate "$new" && echo "validate: PASS"
python3 - "$new" <<'PY'
import json, subprocess, sys, os, re, statistics
b = sys.argv[1]
m = json.load(open(f"{b}/manifest.json")); t = json.load(open(f"{b}/transcript.json"))
work = os.path.join(os.path.dirname(b), ".work", m["id"])
s = json.load(open(f"{work}/session.json"))
def probe(p, sel="format=duration"):
    return float(subprocess.check_output(["ffprobe","-v","error","-show_entries",sel,"-of","csv=p=0",p]).decode().split()[0])
vid = probe(f"{b}/video.mp4")
segs = s["segments"]
wall = sum((x["stop_wall_us"]-x["spawn_wall_us"])/1e6 for x in segs)
first = []
for x in segs:
    pts = subprocess.check_output(["ffprobe","-v","error","-select_streams","v:0","-show_entries","packet=pts_time","-of","csv=p=0",x["files"]["video"]]).decode().split()
    first.append(float(pts[0]) - x["spawn_wall_us"]/1e6)
wall_from_first = wall - sum(first)
print(f"B4 segments: {len(segs)}; pauses in manifest: {m['pauses']}")
print(f"B4 wall clock minus pauses (spawn->stop): {wall:.3f} s; from first frame: {wall_from_first:.3f} s; ffmpeg start latency per segment: {[round(f,3) for f in first]}")
print(f"B4 video.mp4 duration: {vid:.3f} s; diff vs first-frame wall: {abs(vid-wall_from_first)*1000:.0f} ms; diff vs spawn wall: {abs(vid-wall)*1000:.0f} ms")
vol = subprocess.run(["ffmpeg","-hide_banner","-i",f"{b}/audio/system.wav","-af","volumedetect","-f","null","-"],capture_output=True,text=True).stderr
mv = re.search(r"mean_volume: (\S+) dB", vol).group(1); xv = re.search(r"max_volume: (\S+) dB", vol).group(1)
print(f"B4 audio/system.wav mean {mv} dB, max {xv} dB ({'non-silent' if float(mv) > -60 else 'SILENT'})")
def norm(w): return re.sub(r"[^a-z0-9']", "", w.lower())
def wer(ref, hyp):
    r=[w for w in map(norm,ref) if w]; h=[w for w in map(norm,hyp) if w]
    d=list(range(len(h)+1))
    for i in range(1,len(r)+1):
        p=d[:]; d[0]=i
        for j in range(1,len(h)+1):
            d[j]=min(p[j]+1,d[j-1]+1,p[j-1]+(r[i-1]!=h[j-1]))
    return d[len(h)]/max(1,len(r))
mic=[w["text"] for w in t["words"] if w["track"]=="mic"]
sysw=[w["text"] for w in t["words"] if w["track"]=="system"]
ref_n=open("fixtures/audio/narration.txt").read().split()
ref_c=" ".join(l.split(":",1)[-1] for l in open("fixtures/audio/call-2spk.txt").read().splitlines()).split()
print(f"B5 mic words {len(mic)}, WER vs narration.txt (prefix heard): {wer(ref_n[:len(mic)+3], mic)*100:.1f}%")
print(f"B5 system words {len(sysw)}, WER vs call-2spk.txt (prefix heard): {wer(ref_c[:len(sysw)+3], sysw)*100:.1f}%")
print(f"B5 frames {len(m['frames'])}, contact sheet {m.get('contact_sheet')}, speakers {[x['id'] for x in t['speakers']]}")
for a in m["annotations"]:
    print("B6 annotation", json.dumps({k:a.get(k) for k in ("id","kind","t_start","t_end","t_cleared","t","bbox","from","to","color")}))
box=[a for a in m["annotations"] if a["kind"]=="box"]
if box:
    err=max(abs(x-y) for x,y in zip(box[0]["bbox"],[400,300,212,48]))
    print(f"B6 box bbox {box[0]['bbox']} vs [400,300,212,48]: max error {err} px ({'PASS' if err<=2 else 'FAIL'})")
lat=f"{work}/live-latency.json"
if os.path.exists(lat):
    L=json.load(open(lat)); print(f"B7 live pass committed {L['words']} words; speech-to-commit latency median {L['median_ms']} ms, p90 {L['p90_ms']} ms, max {L['max_ms']} ms")
PY
} 2>&1 | tee "$out"
