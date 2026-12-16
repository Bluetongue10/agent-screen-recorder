#!/usr/bin/env python3
"""Write reports/build.html: one self-contained page, screenshots inlined."""
import base64, html, re, subprocess, sys
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
SHOTS = [
    ("app-idle.png", "Control panel, Idle, running on :12"),
    ("app-review-copied.png", "Review of the meeting fixture after Copy for agent"),
    ("e2e-draw.png", "Freeze-and-mark draw mode during a recording"),
    ("e2e-overlay.png", "Live transcript overlay during a Meeting recording"),
    ("e2e-finalise-error.png", "Where the last end-to-end run stopped: Finalise video"),
]

def img(name):
    src = ROOT / "build-review" / name
    if not src.exists():
        return ""
    jpg = subprocess.run(["convert", str(src), "-resize", "1280x>", "-quality", "82", "jpg:-"], capture_output=True).stdout
    return f'data:image/jpeg;base64,{base64.b64encode(jpg).decode()}'

notes = (ROOT / "BUILD-NOTES.md").read_text()
table = re.search(r"\| # \| Result \| Evidence \|\n\|---\|---\|---\|\n((?:\|.*\n)+)", notes).group(1)
rows = ""
for line in table.strip().splitlines():
    cells = [c.strip() for c in line.strip("|").split("|")]
    cls = "ok" if cells[1].startswith("**Pass") else ("bad" if "Not" in cells[1] or "Blocked" in cells[1] else "mid")
    fmt = lambda s: re.sub(r"`([^`]+)`", r"<code>\1</code>", re.sub(r"\*\*([^*]+)\*\*", r"\1", html.escape(s)))
    rows += f'<tr><td class="m">{fmt(cells[0])}</td><td><span class="pill {cls}">{fmt(cells[1])}</span></td><td>{fmt(cells[2])}</td></tr>\n'
gaps = re.search(r"## What does not work, or was not checked\n\n((?:- .*\n)+)", notes).group(1)
gap_items = "".join(f"<li>{re.sub(r'`([^`]+)`', r'<code>\1</code>', re.sub(r'\*\*([^*]+)\*\*', r'<b>\1</b>', html.escape(l[2:])))}</li>" for l in gaps.strip().splitlines())
figs = "".join(f'<figure><img src="{img(n)}" alt="{html.escape(c)}"><figcaption>{html.escape(c)}</figcaption></figure>' for n, c in SHOTS)

page = f"""<!doctype html><html lang="en"><meta charset="utf-8"><title>agentrec first build, 17 Dec 2026</title>
<style>
body{{margin:0;background:#F3F3EF radial-gradient(#0E101226 1px,transparent 1px) 0 0/14px 14px;color:#0E1012;font:15px/1.55 Geist,system-ui,sans-serif}}
.bar{{background:#1A1C1F;color:#F3F3EF;font:13px 'Geist Mono',monospace;padding:8px 20px;letter-spacing:.04em}}
main{{max-width:1080px;margin:0 auto;padding:40px 24px 80px}}
h1{{font-weight:600;letter-spacing:-.045em;font-size:44px;margin:0 0 6px}}
h2{{font:500 11px 'Geist Mono',monospace;letter-spacing:.16em;text-transform:uppercase;color:#0A8A66;margin:40px 0 12px}}
.card{{background:#fff;border:1px solid #0E10121f;border-radius:14px;padding:18px 22px;box-shadow:0 1px 2px #0001,0 8px 24px #0000000a}}
code,pre{{font-family:'Geist Mono',monospace;font-size:13px}} pre{{background:#050607;color:#E8E8E3;border-radius:18px;padding:18px 22px;overflow:auto}}
table{{border-collapse:collapse;width:100%}} td{{border-top:1px solid #0E101214;padding:10px 8px;vertical-align:top}} td.m{{font-weight:600;width:24%}}
.pill{{font:12px 'Geist Mono',monospace;padding:2px 8px;border-radius:6px;white-space:nowrap}} .ok{{background:#52EEBF55}} .bad{{background:#FF514D33}} .mid{{background:#FFC53D55}}
figure{{margin:0 0 22px}} figure img{{width:100%;border:1px solid #0E1012;border-radius:6px}} figcaption{{font:12px 'Geist Mono',monospace;color:#575C63;margin-top:6px}}
.sub{{color:#575C63}}
</style><body><div class="bar">agentrec / build report · build/overnight-linux · 17 Dec 2026</div><main>
<h1>agentrec, first reviewable build</h1><p class="sub">Thursday 17 December 2026, 08:30 AEDT. Linux X11 on this machine. Checkout <code>/workspace/repos/agent-screen-recorder-wt/build</code>, branch <code>build/overnight-linux</code>, local commits only.</p>
<h2>Summary</h2><div class="card"><p>The control panel, bundle core and CLI work on this machine.</p><p>Review and Copy for agent run in the real app. <code>validate</code>, <code>import</code> and <code>attach</code> pass their checks. Global chords and the CLI socket drive the recorder.</p><p>Recording captures screen, mic and system audio, pauses and resumes, draws with freeze-and-mark, and shows the live transcript. The last end-to-end run did not reach a bundle, because the Finalise video step failed. Recording to Review is the main open item.</p></div>
<h2>What you can test</h2><div class="card"><ul><li>Library and Review on the two fixture bundles. Use the tabs, search, the timeline, and Copy for agent with Claude Code, Codex or Cursor, then run <code>xclip -o</code>.</li><li>Start a recording with Ctrl+Alt+Shift+Space or the button. In it, use the capsule, draw mode (the D chord), marks (M), pause (P) and the transcript overlay (T, in Meeting mode).</li><li>Run <code>agentrec validate</code>, <code>agentrec import fixtures/video/demo.mp4 --transcript fixtures/transcripts/demo.srt</code> and <code>agentrec attach &lt;bundle&gt; fixtures/transcripts/call-2spk.zoom.vtt</code>.</li></ul></div>
<h2>How to run it</h2><pre>cd /workspace/repos/agent-screen-recorder-wt/build
./scripts/run-linux.sh                       # builds on first run, opens the panel on :12
AGENTREC_FAKE_MIC=fixtures/audio/narration.wav ./scripts/run-linux.sh   # file instead of the mic
./scripts/play-fixture-call.sh               # in a second terminal, for Meeting mode
scripts/check-e2e.sh                         # automated B4-B8 run against the open app</pre>
<h2>Milestone results</h2><div class="card"><table>{rows}</table></div>
<h2>Screenshots</h2>{figs}
<h2>Known gaps</h2><div class="card"><ul>{gap_items}</ul></div>
</main></body></html>"""
(ROOT / "reports" / "build.html").write_text(page)
print(f"wrote reports/build.html ({len(page)//1024} KB)")
