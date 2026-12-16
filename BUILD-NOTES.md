# agentrec first build: notes for review

Thursday 17 Dec 2026, 08:30 AEDT.

- **Checkout:** `/workspace/repos/agent-screen-recorder-wt/build`
- **Branch:** `build/overnight-linux`. Committed locally only. Nothing pushed, nothing on `main`.
- **Target:** Linux X11 on this machine (`DISPLAY=:12`, xfwm4, no compositor, PulseAudio null devices).

## Summary

The control panel, the bundle core and the CLI work and were checked on this machine.

Recording works up to the bundle. It starts with the Space chord, and the capsule shows the countdown. It records screen, mic and system audio as separate tracks, pauses and resumes, opens freeze-and-mark draw mode, saves marks, and shows the live transcript overlay.

The last end-to-end run did not produce a bundle, because the "Finalise video" step failed. The raw capture is kept, and the error dialog names that step and offers Retry. B4 and B5 are therefore **not passed** in this build. See "What does not work".

## How to run it

```
cd /workspace/repos/agent-screen-recorder-wt/build
./scripts/run-linux.sh
```

The script builds the release binaries on first run, which takes about 2 minutes. It links `agentrec` into `~/.local/bin` and copies the two fixture bundles into `~/Recordings/agentrec`. Then it opens the panel on `$DISPLAY` (default `:12`).

On first launch the transcriber downloads Parakeet TDT 0.6B v3 Q8_0 (740 MB) to `~/.local/share/agentrec/models/`. It is already present on this machine. Nothing else touches the network, and bundles stay in `~/Recordings/agentrec`.

Useful variables:

- `AGENTREC_FAKE_MIC=fixtures/audio/narration.wav` reads that file instead of the mic. This machine's mic is a null source.
- `AGENTREC_LIBRARY=<dir>` changes the library folder.

Things to try:

1. **Review a bundle.** Click "Checkout sync" in the Library. Try the tabs, search, the timeline, and **Copy for agent** with each target chip. Then run `xclip -o` in a terminal to see what was copied.
2. **Record.** Press **Ctrl+Alt+Shift+Space** or click Start recording. Press **Ctrl+Alt+Shift+D** to draw: B is box, A is arrow, P is pen, H is highlighter, S is spotlight, 1/2/3 pick a colour, Ctrl+Z undoes, C clears, Esc leaves. The M chord marks a moment, the P chord pauses, and the Space chord stops. Meeting mode needs `./scripts/play-fixture-call.sh` running in a second terminal.
3. **CLI:**
   - `agentrec validate fixtures/bundles/meeting.agentrec`
   - `agentrec import fixtures/video/demo.mp4 --transcript fixtures/transcripts/demo.srt`
   - `agentrec attach <bundle> fixtures/transcripts/call-2spk.zoom.vtt`
   - `agentrec toggle|draw|pause|mark|overlay|panel` control the running app over `$XDG_RUNTIME_DIR/agentrec.sock`.
4. **Automated end-to-end check:** start the app with `AGENTREC_FAKE_MIC=fixtures/audio/narration.wav` in Meeting mode, then run `scripts/check-e2e.sh`. It writes `build-review/e2e-evidence.txt`.

## Milestones and evidence

| # | Result | Evidence |
|---|---|---|
| B1 Core types, generated schema, validate, README writer, fixture bundles | **Pass** | `cargo test -p agentrec-core -p agentrec-cli`: 14 passed. `agentrec validate` passes `fixtures/bundles/walkthrough.agentrec` (5 annotations, 6 frames, 58 words) and `meeting.agentrec` (4 annotations, 5 frames, 55 words). A deliberately broken copy exits 1 with 4 errors. See `build-review/b1-b2-evidence.txt` |
| B2 Importers, alignment, captions, import, attach | **Pass, with one caveat** | Golden tests for Zoom VTT, Teams VTT, SRT and timestamped text. Alignment finds +1820 ms for the three cue formats and +1760 ms for timestamped text, against a known +1800 ms. `agentrec import fixtures/video/demo.mp4 --transcript fixtures/transcripts/demo.srt` makes a bundle that validates. `agentrec attach` with the Zoom VTT names Priya and Sam. The caveat is that alignment adds a fixed 200 ms lead correction (`ONDEVICE_WORD_LEAD_MS`), because Parakeet's word starts run about 220 ms early on this espeak fixture. It is fitted to one synthetic fixture |
| B3 Control panel: Idle, Library, Processing, Review, Copy for agent | **Pass** | The real Tauri app on `:12`: `build-review/app-idle.png` (next to `mockup-a-idle.png`), `app-review-meeting.png`, `app-review-copied.png`. After clicking Copy for agent, `xclip -o` printed the `claude "Read …/README.md first. …"` prompt (`build-review/b3-evidence.txt`). Mock renders of every state: `build-review/ui-mock-*.png` |
| B4 Recording: separate tracks, countdown, pause/resume, stop | **Not passed** | Run 1: the chord started a recording, the countdown showed (`e2e-countdown.png`), and pause and resume over the CLI made two segments, `seg-001.mkv` and `seg-002.mkv`, each with video plus mic and system audio streams. The call reached `speakers.monitor` (`live-system-001.raw` has data). Stop then deadlocked (fixed, see below). In the final run, stop worked, but `paplay` stalled, so segment 2 ran 796 s and `system.wav` is silent (−91 dB). "Finalise video" then failed with an ffmpeg filter error (`build-review/e2e-finalise-error.png`). The 100 ms duration check was never reached |
| B5 Final transcription, merge/dedupe, frames, full bundle in Review | **Blocked by B4** | The engine works on its own: transcribe-cpp 0.6.0 with Parakeet TDT 0.6B v3 on CPU transcribed an 8.8 s espeak sample word for word in 0.97 s, with ms word times. Merge, dedupe, key frames, contact sheet and the bundle write are implemented in `crates/agentrec-media/src/pipeline.rs`. The same frame, contact-sheet and caption code produced the validated `import` bundle. No recorded bundle exists yet, so WER on a recording was not measured |
| B6 Draw mode: freeze-and-mark, tools, colours, undo, clear, marks | **Pass for the box check** | `xdotool` dragged (400,300) → (612,348). The recording's `session.json` holds box `bbox [400,300,212,48]`, an exact match, plus the arrow from [900,700] to [1100,500] and a mark. The first run was off by (−5,−29), because xfwm4 offset the undecorated window. Making the draw window fullscreen fixed it. All four tools, colours, undo (undo also restores a clear) and clear are in `app/ui/draw.js`, shown in `ui-mock-draw-demo.png`. This was checked in `session.json`, not in a finished `manifest.json`, because of B4 |
| B7 Meeting mode: live pass, overlay, meters, "No call audio" | **Partial** | The overlay showed live YOU lines during the recording (`e2e-overlay.png`, and the screenshot at the 5:23 mark). Measured speech-to-commit latency over 71 committed words: median 3050 ms, p90 4490 ms, max 6652 ms (`live-latency.json` in the work folder). The target is 3 s. CALL lines were not confirmed, because the call audio stalled in the final run |
| B8 Global shortcuts (XGrabKey) and CLI control over a socket | **Pass** | `xdotool key ctrl+alt+shift+space` started a recording in all three runs, and stopped it in the final run. `agentrec panel`, `agentrec mark` and `agentrec pause` answered `ok` over the socket |
| B9 These notes | Done | This file, and `reports/build.html` |

## What does not work, or was not checked

- **Finalise video fails on the last recording.** ffmpeg answered "Invalid data found when processing input" in the concat filter graph. The likely cause is the second segment's fake-mic input ending early, since `-ss` landed past the 21 s narration. The stalled `paplay` made the segment 13 minutes long. Next step: rerun `scripts/check-e2e.sh` with a shorter call wait, and fill a missing or ended audio stream with `anullsrc` instead of relying on `apad`.
- **Stop used to deadlock** when the live transcript was on. Stop held the state lock while joining the live thread. This is fixed in this build, and the final run's stop went through. A clean Meeting-mode stop that ends in a bundle has not been seen yet.
- **Video playback in Review.** WebKitGTK here had no H.264 decoder, so the player falls back to key frames. `gstreamer1.0-libav` was installed at 07:46. It has not been rechecked since.
- **Live transcript.** Speaker attribution compares mic and system loudness per word. Draft words are dimmed as a whole line, not word by word. The median latency is about 3 s, the edge of the target.
- **Not built:** the processing queue (you can't start a recording while one processes), Window and Region capture, the tray item, the consent reminder, shortcut rebinding, and on-device diarization. Retry reruns all processing from `session.json` rather than resuming from the failed step.
- **Temporary first-build shortcuts, marked in code:** ffmpeg subprocess capture (`crates/agentrec-media/src/capture.rs`), opaque windows with freeze-and-mark, and `WEBKIT_DISABLE_DMABUF_RENDERER=1` in `scripts/run-linux.sh`.
- **The UI is plain JavaScript modules, not TypeScript.** There is no bundler in this build.
- **The recorder state machine is in `crates/agentrec-media/src/recorder.rs`, not in `agentrec-core`.** That avoided editing core files while another agent was working in them.

## Layout

- `crates/agentrec-core` holds the types, generated schema (`schema/*.json`), validator, importers, alignment, attach, key frames, README and captions writers, and bundle IO.
- `crates/agentrec-media` holds ffmpeg capture, transcription (transcribe-cpp), the live pass, the processing pipeline, the media importer and the recorder state machine.
- `crates/agentrec-cli` builds the `agentrec` binary.
- `app/src-tauri` is the Tauri 2 shell: commands, windows, hotkeys and the socket. `app/ui` is the panel, capsule, overlay and draw surface, styled with `system.css` from the mockups.
- `fixtures/` holds the test data. `scripts/make-fixtures.sh` regenerates it.
- `scripts/` holds `run-linux.sh`, `play-fixture-call.sh` and `check-e2e.sh`.
