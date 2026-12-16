#!/usr/bin/env bash
# Rebuilds every file under fixtures/. Rerunnable; outputs are overwritten.
# Needs espeak-ng, ffmpeg, python3, cargo, and the Parakeet word dumper
# (PARAKEET_WORDS, default /tmp/parakeet-words) with its model (PARAKEET_MODEL).
set -euo pipefail

ROOT="$(cd "$(dirname "$0")/.." && pwd)"
FIX="$ROOT/fixtures"
PARAKEET_WORDS="${PARAKEET_WORDS:-/tmp/parakeet-words}"
PARAKEET_MODEL="${PARAKEET_MODEL:-$HOME/.local/share/agentrec/models/parakeet-tdt-0.6b-v3-Q8_0.gguf}"
WORK="$(mktemp -d)"
trap 'rm -rf "$WORK"' EXIT

mkdir -p "$FIX/audio" "$FIX/transcripts" "$FIX/video" "$FIX/bundles"

pcm16k() { ffmpeg -nostdin -loglevel error -y -i "$1" -ar 16000 -ac 1 -c:a pcm_s16le -map_metadata -1 -fflags +bitexact "$2"; }

# Each line: voice<TAB>speaker<TAB>text. Utterances are laid out by build_track below.
cat > "$WORK/narration.lines" <<'EOF'
en-us	Kaito	Here is the login page on a narrow window.
en-us	Kaito	Look at the top right corner of the header.
en-us	Kaito	The login button slides under the search field when the window gets narrow.
en-us	Kaito	I will draw a box around it, and this arrow shows where the button should sit.
en-us	Kaito	The error banner below also overlaps the footer after a resize.
EOF

cat > "$WORK/call.lines" <<'EOF'
en-us+f3	Priya	Thanks for joining. The checkout page is failing for some customers since the release on Monday.
en-gb+m3	Sam	I saw the alerts. Which step fails, the address form or the payment step?
en-us+f3	Priya	The payment step. When the card form loads, the pay button stays grey and nothing happens.
en-gb+m3	Sam	Does it happen on every browser, or only on Safari?
en-us+f3	Priya	Mostly Safari on phones. Desktop Chrome looks fine in our tests.
en-gb+m3	Sam	Then I suspect the new script that validates the postcode field.
en-us+f3	Priya	That makes sense. The console shows an error about an undefined region.
en-gb+m3	Sam	Right, the region list loads late, so the button never becomes active.
en-us+f3	Priya	Can we add a fallback while the list is loading?
en-gb+m3	Sam	Yes. I will ship a patch today and add a test for slow networks.
en-us+f3	Priya	Great. Please send me the build when it is ready so I can check it on my phone.
en-gb+m3	Sam	Will do. I will post the link in the channel this afternoon.
EOF

# Renders each line with espeak-ng, then concatenates at 16 kHz with silence so that
# every utterance starts at (whole second + PHASE ms). With PHASE=800 and a transcript
# shift of -1800 ms, every shifted cue starts on a whole second, which keeps the
# one-second resolution of the timestamped-text format exact.
build_track() {
	local lines="$1" out_wav="$2" out_tsv="$3" lead_ms="$4" phase_ms="$5"
	local i=0
	while IFS=$'\t' read -r voice speaker text; do
		i=$((i + 1))
		espeak-ng -v "$voice" -s 165 -w "$WORK/u$i.raw.wav" "$text"
		pcm16k "$WORK/u$i.raw.wav" "$WORK/u$i.wav"
		printf '%s\t%s\t%s\n' "$WORK/u$i.wav" "$speaker" "$text"
	done < "$lines" > "$WORK/clips.tsv"
	python3 -I - "$WORK/clips.tsv" "$out_wav" "$out_tsv" "$lead_ms" "$phase_ms" <<'PY'
import sys, wave, math
clips, out_wav, out_tsv, lead, phase = sys.argv[1], sys.argv[2], sys.argv[3], int(sys.argv[4]), int(sys.argv[5])
rate = 16000
pcm = bytearray()
rows = []
t = lead
for line in open(clips):
    path, speaker, text = line.rstrip("\n").split("\t")
    start = math.ceil((t - phase) / 1000) * 1000 + phase
    pcm += b"\0\0" * ((start * rate // 1000) - len(pcm) // 2)
    with wave.open(path) as w:
        frames = w.readframes(w.getnframes())
    pcm += frames
    end = start + (len(frames) // 2) * 1000 // rate
    rows.append((start, end, speaker, text))
    t = end + 400
pcm += b"\0\0" * (rate // 2)
with wave.open(out_wav, "wb") as w:
    w.setnchannels(1); w.setsampwidth(2); w.setframerate(rate); w.writeframes(bytes(pcm))
with open(out_tsv, "w") as f:
    f.write("start_ms\tend_ms\tspeaker\ttext\n")
    for r in rows:
        f.write("%d\t%d\t%s\t%s\n" % r)
PY
	pcm16k "$out_wav" "$WORK/bitexact.wav" && mv "$WORK/bitexact.wav" "$out_wav"
}

build_track "$WORK/narration.lines" "$FIX/audio/narration.wav" "$FIX/audio/narration.utterances.tsv" 600 0
cut -f3 "$WORK/narration.lines" > "$FIX/audio/narration.txt"
build_track "$WORK/call.lines" "$FIX/audio/call-2spk.wav" "$FIX/audio/call-2spk.utterances.tsv" 2000 800
cut -f2,3 "$WORK/call.lines" | sed 's/\t/: /' > "$FIX/audio/call-2spk.txt"

# Imported transcripts: the true utterance times minus 1800 ms, so alignment must find +1800.
python3 -I - "$FIX" <<'PY'
import sys
fix = sys.argv[1]
SHIFT = 1800

def rows(path):
    out = []
    for line in open(path).read().splitlines()[1:]:
        s, e, spk, text = line.split("\t")
        out.append((int(s), int(e), spk, text))
    return out

def ts(ms, sep="."):
    h, ms = divmod(ms, 3600000); m, ms = divmod(ms, 60000); s, ms = divmod(ms, 1000)
    return "%02d:%02d:%02d%s%03d" % (h, m, s, sep, ms)

def hms(ms):
    h, ms = divmod(ms, 3600000); m, ms = divmod(ms, 60000)
    return "%02d:%02d:%02d" % (h, m, ms // 1000)

call = [(s - SHIFT, e - SHIFT, spk, text) for s, e, spk, text in rows(fix + "/audio/call-2spk.utterances.tsv")]
with open(fix + "/transcripts/call-2spk.zoom.vtt", "w") as f:
    f.write("WEBVTT\n")
    for i, (s, e, spk, text) in enumerate(call, 1):
        f.write("\n%d\n%s --> %s\n%s: %s\n" % (i, ts(s), ts(e), spk, text))
with open(fix + "/transcripts/call-2spk.teams.vtt", "w") as f:
    f.write("WEBVTT\n")
    for i, (s, e, spk, text) in enumerate(call, 1):
        f.write("\n8d1f3c2a-55e1-4c1b-9e3f-0b7c%08d/%d-0\n%s --> %s\n<v %s>%s</v>\n" % (i, i, ts(s), ts(e), spk, text))
with open(fix + "/transcripts/call-2spk.srt", "w") as f:
    for i, (s, e, spk, text) in enumerate(call, 1):
        f.write("%d\n%s --> %s\n%s: %s\n\n" % (i, ts(s, ","), ts(e, ","), spk, text))
with open(fix + "/transcripts/call-2spk.txt", "w") as f:
    for s, e, spk, text in call:
        f.write("[%s] %s: %s\n" % (hms(s), spk, text))

demo = rows(fix + "/audio/narration.utterances.tsv")
with open(fix + "/transcripts/demo.srt", "w") as f:
    for i, (s, e, spk, text) in enumerate(demo, 1):
        f.write("%d\n%s --> %s\n%s\n\n" % (i, ts(s, ","), ts(e, ","), text))
PY

"$PARAKEET_WORDS" "$PARAKEET_MODEL" "$FIX/audio/call-2spk.wav" > "$FIX/transcripts/call-2spk.ondevice.json"
"$PARAKEET_WORDS" "$PARAKEET_MODEL" "$FIX/audio/narration.wav" > "$FIX/transcripts/narration.ondevice.json"

NARR_S="$(ffprobe -v error -show_entries format=duration -of csv=p=0 "$FIX/audio/narration.wav")"
FONT="$(fc-match -f '%{file}' 'DejaVu Sans:bold' 2>/dev/null || true)"
FONTOPT=""
[ -n "$FONT" ] && FONTOPT="fontfile='$FONT':"
ffmpeg -nostdin -loglevel error -y \
	-f lavfi -i "color=c=0xf4f4f6:s=1280x720:r=10:d=$NARR_S" \
	-i "$FIX/audio/narration.wav" \
	-filter_complex "[0:v]drawbox=x=0:y=0:w=1280:h=72:color=0x1f2937:t=fill,\
drawtext=${FONTOPT}text='Acme Store':x=32:y=22:fontsize=28:fontcolor=white,\
drawbox=x=820:y=18:w=360:h=36:color=white:t=fill,\
drawtext=${FONTOPT}text='Search':x=836:y=26:fontsize=20:fontcolor=0x6b7280,\
drawbox=x=1120:y=16:w=120:h=40:color=0x2563eb:t=fill,\
drawtext=${FONTOPT}text='Log in':x=1146:y=26:fontsize=20:fontcolor=white,\
drawbox=x=160:y=600:w=960:h=48:color=0xfecaca:t=fill,\
drawtext=${FONTOPT}text='Something went wrong. Try again.':x=180:y=612:fontsize=22:fontcolor=0x991b1b,\
drawtext=${FONTOPT}text='%{pts\\:hms}':x=32:y=680:fontsize=20:fontcolor=0x374151[v]" \
	-map "[v]" -map 1:a -c:v libx264 -preset veryfast -crf 30 -pix_fmt yuv420p \
	-c:a aac -b:a 48k -shortest -movflags +faststart "$FIX/video/demo.mp4"

cargo run --quiet -p agentrec-cli --example make-fixture-bundles -- "$FIX"

echo "fixtures rebuilt in $FIX"
