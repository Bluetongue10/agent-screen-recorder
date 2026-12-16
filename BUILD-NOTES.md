# agentrec first build: notes for review

Thursday 17 Dec 2026, updated 10:40 AEDT.

- **Checkout:** `/workspace/repos/agent-screen-recorder-wt/build`
- **Branch:** `build/overnight-linux`. Committed locally only. Nothing pushed, nothing on `main`.
- **Target:** Linux X11 on this machine (`DISPLAY=:12`, xfwm4, no compositor, PulseAudio null devices).

## Summary

A real recording now goes from the Space chord to a finished, validated bundle in Review, in both Walkthrough and Meeting mode. The drawn box, the arrow and the pointer mark reach `manifest.json` at the exact pixels they were drawn. Review plays the recorded video with captions.

Three bugs blocked this at 08:30, and all three are fixed:

- **The fake mic flooded capture.** `AGENTREC_FAKE_MIC` used to dump the whole file in the first instant, which starved ffmpeg. It is now paced in real time through a FIFO and needs no PulseAudio module.
- **Audio could run longer than the video.** Each segment's audio was trimmed by jittery timestamps. It is now trimmed by sample count, so tracks match the video length exactly.
- **WebKitGTK could not play video through Tauri's asset scheme.** Review now loads video and captions from a token-protected HTTP server on 127.0.0.1.

**This test machine stalls.** The VM freezes for 45 s to 8 minutes at a time, and `dmesg` shows `virtio_balloon: Out of puff!`. During a freeze nothing runs, including the test script's own `sleep`. Most end-to-end runs today hit at least one freeze. The app recorded every freeze faithfully: the video holds the last frame and still matches the wall clock within 15 ms. But transcripts from stalled runs are worse, because the narration is cut around the freeze. The evidence script now reports stalls, so a reader can tell a clean run from a stalled one.

## How to run it

```
cd /workspace/repos/agent-screen-recorder-wt/build
./scripts/run-linux.sh
```

The script builds the release binaries on first run, which takes about 2 minutes. It links `agentrec` into `~/.local/bin` and copies the two fixture bundles into `~/Recordings/agentrec`. Then it opens the panel on `$DISPLAY` (default `:12`). The Parakeet model (740 MB) is already in `~/.local/share/agentrec/models/`. Nothing goes over the network, and bundles stay in `~/Recordings/agentrec`.

- `AGENTREC_FAKE_MIC=fixtures/audio/narration.wav ./scripts/run-linux.sh` uses the narration as the mic, paced in real time. This machine's real mic is a silent null source.
- `./scripts/play-fixture-call.sh` plays the two-voice call into `speakers`, as a meeting app would. Run it in a second terminal for Meeting mode.

Things to try:

1. **Walkthrough.** Press **Ctrl+Alt+Shift+Space**. After the countdown, press **Ctrl+Alt+Shift+D** to draw: B is box, A is arrow, P is pen, H is highlighter, S is spotlight, 1/2/3 pick a colour, Ctrl+Z undoes, C clears, M marks at the pointer, and Esc leaves draw mode. The P chord pauses and resumes, the M chord marks a moment, and the Space chord stops. Processing takes a few seconds, then Review opens.
2. **Meeting.** Pick the Meeting card, start, and run `./scripts/play-fixture-call.sh`. CALL lines appear in the overlay on the right within a few seconds.
3. **Review.** Play the video with captions. Click transcript rows to seek, and use the timeline and tabs. Then use **Copy for agent** and run `xclip -o`.
4. **CLI:**
   - `agentrec validate ~/Recordings/agentrec/<bundle>`
   - `agentrec process ~/Recordings/agentrec/.work/<id>` reruns processing on a kept capture.
   - `agentrec import fixtures/video/demo.mp4 --transcript fixtures/transcripts/demo.srt`
   - `agentrec attach <bundle> fixtures/transcripts/call-2spk.zoom.vtt`
   - `agentrec toggle|draw|pause|mark|overlay|panel`
5. **Automated end-to-end check.** Each of these launches the app itself and writes `build-review/e2e-<mode>-evidence.txt`:
   - `scripts/check-e2e.sh walkthrough`
   - `scripts/check-e2e.sh meeting`
   - `AGENTREC_FAKE_MIC= scripts/check-e2e.sh meeting`, which plays the call only, with the real silent mic

## Milestones and evidence

| # | Result | Evidence |
|---|---|---|
| B1 Core types, generated schema, validate, README writer, fixture bundles | **Pass** | `cargo test -p agentrec-core -p agentrec-cli`: 14 passed. `agentrec validate` passes `fixtures/bundles/walkthrough.agentrec` (5 annotations, 6 frames, 58 words) and `meeting.agentrec` (4 annotations, 5 frames, 55 words). A deliberately broken copy exits 1 with 4 errors. See `build-review/b1-b2-evidence.txt` |
| B2 Importers, alignment, captions, import, attach | **Pass, with one caveat** | Golden tests for Zoom VTT, Teams VTT, SRT and timestamped text. Alignment finds +1820 ms for the three cue formats and +1760 ms for timestamped text, against a known +1800 ms. `agentrec import fixtures/video/demo.mp4 --transcript fixtures/transcripts/demo.srt` makes a bundle that validates. `agentrec attach` with the Zoom VTT names Priya and Sam. The caveat is that alignment adds a fixed 200 ms lead correction (`ONDEVICE_WORD_LEAD_MS`), because Parakeet's word starts run about 220 ms early on this espeak fixture. It is fitted to one synthetic fixture |
| B3 Control panel: Idle, Library, Processing, Review, Copy for agent | **Pass** | The real Tauri app on `:12`: `build-review/app-idle.png` (next to `mockup-a-idle.png`), `app-review-meeting.png`, `app-review-copied.png`. After clicking Copy for agent, `xclip -o` printed the `claude "Read …/README.md first. …"` prompt (`build-review/b3-evidence.txt`). Mock renders of every state: `build-review/ui-mock-*.png` |
| B4 Recording: separate tracks, countdown, pause/resume, stop | **Pass** | Every end-to-end run since 09:50 made a bundle. For the clean call-only Meeting run (10:23, no stalls): video stream 29.483 s against wall clock minus pauses 29.488 s, a 5 ms difference against a 100 ms limit. `system.wav` averages −21.9 dB with the fixture call playing. Separate `audio/mic.wav` and `audio/system.wav`, and video.mp4 has H.264, AAC and a mov_text track. The pause is recorded in `manifest.pauses`. Countdown: `e2e-*-countdown.png`. See `build-review/e2e-meeting-evidence.txt` |
| B5 Final transcription, merge/dedupe, frames, full bundle in Review | **Pass** | Every recorded bundle passes `agentrec validate`. Walkthrough at 09:52, with no stall: 55 mic words, WER 6.9% against `narration.txt`. Runs with a VM stall scored 18% to 31%, because the narration is cut around the freeze. Call-only Meeting: 58 CALL words, speakers `you` and `call`. Every annotation and mark is in a key frame, and there is a contact sheet. Review of a recorded bundle: `e2e-bundle-review.png`, `e2e-meeting-review.png` |
| B6 Draw mode: freeze-and-mark, tools, colours, undo, clear, marks | **Pass** | `xdotool` drew in the freeze-and-mark window. `manifest.json` has box `bbox [400,300,212,48]` (expected exactly that), arrow `from [900,700] to [1100,500]`, and a pointer mark `at [1300,420]`, all exact. The same results held in every run since 09:50, in both modes. `t_cleared` is set when draw mode ends. `e2e-*-draw.png` |
| B7 Meeting mode: live pass, overlay, meters, "No call audio" | **Pass, latency over target** | With the call playing, CALL lines appear in the overlay, with draft words dimmed and marks inline (`e2e-meeting-call.png`). Measured speech-to-commit latency, call-only run: 45 words, median 3653 ms, p90 5688 ms. That is over the 3 s target, and one 64.6 s outlier sample needs a look. The "No call audio" chip appeared when the call had ended (`e2e-meeting-call-overlap.png`) |
| B8 Global shortcuts (XGrabKey) and CLI control over a socket | **Pass** | `xdotool key ctrl+alt+shift+space` started a recording in all three runs, and stopped it in the final run. `agentrec panel`, `agentrec mark` and `agentrec pause` answered `ok` over the socket |
| B9 These notes | Done | This file, and `reports/build.html` |

## What does not work, or was not checked

- **Live speaker attribution is per word, by loudness.** When narration and the call overlap, the live overlay mixes YOU and CALL word by word (`e2e-meeting-call-overlap.png`). Right after a resume, one CALL line was labelled YOU even with a silent mic. The final transcript is not affected, because it transcribes `mic.wav` and `system.wav` separately.
- **Live latency** has a median of 3.6 s against a 3 s target, and one 64.6 s outlier sample, not yet explained.
- **The capsule window is taller than designed.** It is 760x200 instead of 64 px high, because xfwm4 ignores the size limits. The controls are correct, with black space below them.
- **The panel header keeps saying "transcriber loading"** after the model has loaded. It reads setup once when the page loads. Processing works regardless.
- **The VM freezes.** Several runs include multi-minute stalls (see Summary). Durations stay consistent across a stall, but a real user's laptop suspending mid-recording would also leave a long held frame. Pausing on suspend is not built.
- **Not built:** the processing queue (you can't start while one processes), Window and Region capture, the tray item, the consent reminder, and shortcut rebinding. Retry reruns all processing from `session.json`, rather than resuming from the failed step.
- **Temporary first-build shortcuts, marked in code:** ffmpeg subprocess capture (`crates/agentrec-media/src/capture.rs`), freeze-and-mark on opaque windows, `WEBKIT_DISABLE_DMABUF_RENDERER=1`, and the local media server (`app/src-tauri/src/media.rs`).
- **Changes from the spec:** the UI is plain JavaScript modules, not TypeScript. The recorder state machine is in `crates/agentrec-media/src/recorder.rs`, not in `agentrec-core`. Alignment adds a 200 ms lead correction fitted to the espeak fixture (B2).

## Layout

- `crates/agentrec-core` holds the types, generated schema (`schema/*.json`), validator, importers, alignment, attach, key frames, README and captions writers, and bundle IO.
- `crates/agentrec-media` holds ffmpeg capture, transcription (transcribe-cpp), the live pass, the processing pipeline, the media importer and the recorder state machine.
- `crates/agentrec-cli` builds the `agentrec` binary.
- `app/src-tauri` is the Tauri 2 shell: commands, windows, hotkeys and the socket. `app/ui` is the panel, capsule, overlay and draw surface, styled with `system.css` from the mockups.
- `fixtures/` holds the test data. `scripts/make-fixtures.sh` regenerates it.
- `scripts/` holds `run-linux.sh`, `play-fixture-call.sh` and `check-e2e.sh`.
