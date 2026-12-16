# agentrec product spec and control panel

16 Dec 2026. Branch `spec/control-panel-meetings`, based on `plan/initial` at f5434d1. This is a spec plus mockups, with no app code. `PLAN.md` holds the research and architecture. This spec decides what the product does, what it looks like, and what the first build contains. Where the two disagree, this spec wins. [Where this spec changes PLAN.md](#where-this-spec-changes-planmd) lists the differences.

## Summary

- agentrec records the screen with your voice, and in Meeting mode with the call audio too. You can draw on the screen while it records. When you stop, it writes a folder that coding agents read: video, a transcript with word times and speakers, your drawings and marks as data, key frames, captions, and a README.
- Meetings are a first-class mode. Meeting mode records the mic and the system audio as separate tracks. It shows a live transcript on screen, labelled YOU and CALL. After the call, you can attach the meeting app's own transcript (Zoom, Teams, VTT, SRT, timestamped text). agentrec aligns that transcript to the recording and uses its speaker names.
- The control panel is one light window. It holds setup, the library, processing and review. While you record, a dark capsule floats on screen with the timer and controls. The drawing toolbar and the transcript overlay float beside it.
- Global shortcuts use one chord per OS plus a letter. The chord is `⌥⇧` on macOS and `Ctrl+Alt+Shift` on Windows and Linux. Space starts and stops a recording. D toggles draw mode, P pauses, M marks a moment, T toggles the transcript overlay, and A shows the panel.
- The first reviewable build targets Linux X11, because that is the machine the owner tests on. It records with ffmpeg, draws with freeze-and-mark (this desktop has no compositor), and transcribes on CPU. It also imports transcripts and has the full review and "copy for agent" flow.
- The look is a light Treg base (off-white dot grid, Geist Pixel headlines, mono labels, mint glow, black terminal panel) with Jev chrome (black title bars, bevelled retro dialogs, dithered magenta and cyan clouds). The app mark is `design/refs/jt-1.svg`.

## Goals

1. One recording gives an agent everything it needs. That means what was said and by whom, what was drawn and marked, and the frames, all on one clock.
2. Meetings become agent input. A design review or bug triage call turns into the same bundle as a solo walkthrough.
3. Everything stays on the machine. Capture, transcription and storage are local. Nothing is uploaded.
4. You never leave the app you are recording. Start, draw, mark, pause and stop all work from global shortcuts.
5. One bundle format on macOS, Windows and Linux, with the same fields everywhere.

v1 leaves out cloud sharing, bots that join calls, calendar integration, video editing beyond what review needs, and summaries written by an LLM inside the app. The agent that reads the bundle does the summarising.

## Meeting transcripts

The owner asked on 16 Dec 2026 at 10:33 PM: "it should be used to overlay and record meeting transcripts etc as well."

### What the request means

This spec reads the request as five capabilities:

1. **Record a meeting.** Capture the screen, the mic and the system audio. The mic and system audio stay separate tracks.
2. **Transcribe both sides on-device.** Mic speech is YOU and system audio is CALL. Named speakers come from an imported transcript.
3. **Overlay the live transcript on screen** while recording, as a side panel or a caption bar.
4. **Import the meeting app's transcript** (VTT, SRT, Zoom, Teams, timestamped text). Align it to the recording and use its speaker names.
5. **Overlay a transcript after the fact.** Attach a transcript to an existing bundle, or import any video plus a transcript into a new bundle. The overlay is a `captions.vtt` sidecar and a soft subtitle track in `video.mp4`, which every player can show. Burned-in captions come later.

Assumptions:

- "etc." covers other long talks, such as interviews, lectures and demos. They use Meeting mode, and there is no separate mode for them.
- The user is allowed to record the call. agentrec shows a recording capsule, and the first meeting recording shows a one-time reminder to tell the other people. agentrec never joins or announces itself in a call.
- Headphones give the cleanest result. Without them, the mic hears the call too, and a dedupe pass removes the echoed words.
- Live text is a draft. The transcript written after stop replaces it.
- On-device speaker separation within the call audio (diarization) is not in v1. Remote speakers are CALL until an import names them.

### How it works

**Capture.** In Meeting mode, the recorder opens three inputs on one clock: the screen, the mic, and the system audio.

| OS | System audio source |
|---|---|
| macOS 15+ | ScreenCaptureKit audio, with `excludesCurrentProcessAudio` |
| Windows 11 | WASAPI loopback on the default render device |
| Linux | The monitor source of the default sink (`<sink>.monitor`) through PulseAudio or PipeWire |

`video.mp4` gets one AAC track that mixes both. The transcriber reads `audio/mic.wav` and `audio/system.wav`, which are 16 kHz mono each.

**Live transcript.** Every 1.5 s, the live pass transcribes the last 6 s of a mono mix of both inputs. It commits a word once two passes in a row agree on it. Each word takes the speaker of the louder input over its time span, YOU for the mic and CALL for system audio. The overlay shows committed words bright and draft words dim. The latency target is 3 s from speech to a committed word on an 8-core CPU. That number is a target, not a measurement, and build milestone B7 measures it. Live text goes to the recording's work folder for crash recovery and is not part of the bundle.

**Final transcript.** After stop, the final pass transcribes `mic.wav` and `system.wav` separately and merges the words by time. The dedupe pass then drops a mic segment when 70% or more of its words also appear in an overlapping system segment and the mic level was at least 10 dB lower. Both thresholds are starting values to tune.

**Import and alignment.** The importer parses the file into cues with optional speaker names. It spreads each cue's words evenly over the cue's time span. It then searches offsets from -120 s to +120 s in 100 ms steps. For each offset, it counts the imported words that match an on-device CALL word within 600 ms. It takes the best offset and refines it in 20 ms steps. If fewer than 20% of the imported words match, Review flags the alignment as low confidence and offers an offset slider.

**Which text wins.** On-device words stay the canonical text, because they carry word times. The import supplies names. Each CALL segment takes the speaker of the imported cue that overlaps it most. A segment with no overlapping cue stays CALL. With no on-device call audio, the imported cues become the transcript, and `granularity` is `"cue"`. This happens when you import a Zoom cloud recording, for example.

### Transcript sources

| Source | When it runs | Timing | Speakers | Stored as |
|---|---|---|---|---|
| Narration (mic) | After stop, plus live when the overlay is on | Word, ms | YOU | track `mic` |
| Call audio (system) | After stop, plus live in Meeting mode | Word, ms | CALL, or names from an import | track `system` |
| Imported file | When you attach or import it | Cue, ms | From the file | track `import`, original file kept in `imports/` |

The importers in v1 handle these formats:

- **WebVTT.** A speaker comes from a `<v Name>` voice tag (Teams) or a leading `Name: ` (Zoom).
- **SRT.** A speaker comes from a leading `Name: ` when the cue has one.
- **Timestamped text.** Lines like `[00:12:03] Name: text` or `Name  00:12:03` followed by text, as in Otter and Meet exports. When timestamps are sparse, alignment leans on on-device words.
- **agentrec `transcript.json`**, so bundles round-trip.

An unknown format fails with a message that quotes the first three lines of the file.

## Control panel

The control panel is a Tauri 2 window, 1280x800 by default and 960x640 at minimum. It has a Library sidebar and a main area that shows setup, processing or review. During a recording, the panel hides itself and three floating windows take over: the capsule, the drawing toolbar and the transcript overlay. A tray or menu-bar item offers Start, Stop, Show panel and the five newest recordings.

### States

The recorder is one state machine in the core. The panel and the floating windows render whatever state the core reports.

| State | What you see | Leaves by |
|---|---|---|
| Idle | Panel with setup and Library | Start (Space chord or button) to Countdown |
| Countdown | Capsule shows 3, 2, 1. Esc cancels | Timer to Recording. Esc to Idle |
| Recording | Capsule with timer, mode, meters and buttons. In Meeting mode, also the transcript overlay | D chord to Drawing. P chord to Paused. Space chord to Processing |
| Drawing | Recording, plus the toolbar. The pointer draws instead of clicking | D chord or Esc back to Recording |
| Paused | Capsule turns amber and the timer stops. Drawing is off. Video and audio stop | P chord to Recording. Space chord to Processing |
| Processing | Panel shows steps and progress | Done to Review. A failure shows a retry |
| Review | Panel shows the bundle with transcript, annotations, frames and "Copy for agent" | New recording to Idle |
| Error | A retro dialog names the failed step and offers Retry | Retry to the state that failed, or Idle |

Meeting mode is not a separate state. It is a setting that holds through Recording, Drawing and Paused. It turns on system audio, the live transcript, and the transcript overlay. Paused time is cut from the video, and the manifest records where each pause happened. One processing job runs at a time. A new recording may start while one processes, and its processing waits in a queue.

### Idle setup and the library

![Control panel, idle, with Walkthrough selected](design/mockups/png/a-idle.png)

The setup area is a diagram, borrowed from Treg's hero. Inputs sit on the left, the record mark in the centre, and the bundle the agent will read on the right, with thin lines joining them. The inputs are:

- **Mode.** Walkthrough is screen, mic and drawing, transcribed after stop. Meeting is screen, mic and system audio, with a live overlay and speakers.
- **Screen.** Display, Window or Region. macOS and Wayland use the system picker. X11 and Windows use agentrec's own picker. The card shows a thumbnail, the resolution, 30 fps and a cursor toggle.
- **Microphone.** Device menu and a live level meter.
- **System audio.** A toggle and a level meter. It is off in Walkthrough and on in Meeting, and you can change it in either mode.
- **Transcript.** Engine and model, language (auto by default), the live toggle, and "Import video or transcript…".

The Library lists bundles in `~/Recordings/agentrec`, newest first, each with a thumbnail, title, mode and duration. The record button sits under the mark, with the shortcut shown in keycaps. A shortcut bar along the bottom lists every global key.

### Recording and draw mode

![Recording in Walkthrough mode with draw mode on](design/mockups/png/b-recording.png)

The capsule floats at the top centre of the recorded display. You can drag it. It shows the blinking record dot, the timer in Geist Pixel (m:ss, then h:mm:ss after an hour), the mode, the level meters, and the buttons for draw, mark, pause and stop. In draw mode, the toolbar appears at the bottom centre and the pointer draws.

| Tool | Key in draw mode | Records |
|---|---|---|
| Pen | P | `ink`, style `pen` |
| Highlighter | H | `ink`, style `highlighter` |
| Box | B | `box` |
| Arrow | A | `arrow` |
| Spotlight | S. Press S again to switch rectangle and ellipse | `spotlight`. Everything outside the shape dims to 55% |
| Colour | 1 coral `#FF514D`, 2 amber `#FFC53D`, 3 cyan `#22B8F0` | `color` on the next mark |
| Undo | Ctrl+Z, or ⌘Z on macOS | Removes the last mark from the record |
| Clear all | C. Undo restores it | Sets `t_cleared` on every visible mark |
| Leave draw mode | Esc or the D chord | Ends Drawing |

These keys work only while draw mode holds the keyboard. The global chords keep working. Marks stay on screen after you leave draw mode until you clear them. With freeze-and-mark, marks clear when you leave draw mode, and `t_cleared` records that moment.

**Mark a moment.** The M chord adds a `mark` annotation at the current time, with no drawing. It is for meetings, where you cannot stop to draw. In draw mode, M places the flag at the pointer. You can add a label to a mark in Review. Every mark gets a key frame.

**How the overlay draws, per desktop.**

| Desktop | Draw surface | Overlay in the video |
|---|---|---|
| macOS, Windows | Transparent click-through window above everything | Excluded. Frames get ink from the core renderer |
| Linux with a compositor (KDE, wlroots, X11 with compositing) | Transparent window. Layer-shell on Wayland, override-redirect on X11 | Burned in |
| Linux without a compositor, and GNOME | Freeze-and-mark. A full-screen window shows the last frame and you draw on it. Recording continues | Burned in |

`video.overlay` in the manifest says which case applies, so readers never branch on the OS.

### Meeting mode and the live transcript overlay

![Meeting mode with the live transcript overlay](design/mockups/png/c-meeting.png)

The overlay docks to the right edge of the recorded display, 360 px wide. It lists lines with a mono time, a speaker chip and the text. Marks appear inline. The current line shows draft words dimmed with a block cursor. The header has Pin, Hide and the T chord. The other layout is a two-line caption bar at the bottom centre (state 09 in the states sheet). You pick one in settings, and the side panel is the default. The overlay never takes focus.

The capsule in Meeting mode shows separate YOU and CALL meters and an overlay toggle. If the CALL meter stays flat for 10 s while recording, the capsule shows "No call audio" so the user can fix the source before the call is lost.

### Paused, processing and errors

![Capsule and overlay states](design/mockups/png/e-states.png)

Paused turns the capsule amber and freezes the timer. Processing runs these steps in order: finalise the video, transcribe, merge and dedupe, align imports, pick key frames, render frames and the contact sheet, then write `captions.vtt`, `README.md` and, last, `manifest.json`. The panel shows each step with progress and an estimate. An error dialog names the step that failed and keeps the raw capture, so Retry resumes from that step.

### Review and copy for agent

![Review after stop, with transcript, annotations and copy for agent](design/mockups/png/d-review.png)

Review shows the following:

- **Header.** Title (editable), mode, date, duration, resolution, speaker count, marks, frames, the import source and offset, and the transcription time.
- **Player.** Plays the video or a key frame, with captions on.
- **Timeline.** One lane per speaker, plus lanes for annotations and frames. Click to seek.
- **Tabs.** Transcript, Annotations and Frames, with search. Transcript rows show inline tags for the marks and drawings made during that line. Click a row to seek.
- **Actions.** Copy path, Reveal in folder, Export captions .vtt, and Attach transcript….
- **The "Give this to your agent" panel.** It has a target chip (Claude Code, Codex, Cursor), a task line you can edit, a preview, and **Copy for agent**.

"Copy for agent" copies this prompt. Paths are absolute, and the task line defaults to "Fix the issues marked in the recording.":

```
Read <bundle>/README.md first. It turns a screen recording into text and images:
what was said and by whom, what was drawn and marked, and key frames.
Times are ms into video.mp4. Coordinates are pixels in the frame images.

<task line>
```

The target chip chooses the clipboard form. Claude Code gets `claude "<prompt>"` and Codex gets `codex "<prompt>"`, each ready to paste into a terminal in the user's repo. Cursor and other agents get the prompt text for their chat. A toast confirms the copy. The clipboard holds paths only, never media.

## Bundle additions for meetings

The bundle stays `agentrec.bundle/v1`. Nothing has shipped, so meeting support goes into v1 directly instead of becoming v2.

```
2026-12-16_2231_checkout-sync.agentrec/
  manifest.json            written last; its presence means the bundle is complete
  README.md                adds a Who column to the timeline
  transcript.json          speakers and tracks added
  captions.vtt             new: <v Name> cues, at most 2 lines of 42 characters
  video.mp4                AAC mix of mic and system audio, plus a mov_text subtitle track
  audio/mic.wav            replaces audio.wav: 16 kHz mono, what the transcriber read
  audio/system.wav         new, Meeting mode only
  imports/zoom-transcript.vtt   new: the attached file, unchanged
  frames/  contact-sheet.png    as in PLAN.md
```

These fields are new in `manifest.json`:

```json
{
	"mode": "meeting",
	"video": { "file": "video.mp4", "width": 1920, "height": 1200, "fps": 30, "overlay": "burned", "subtitles": "mov_text" },
	"audio": { "tracks": [
		{ "id": "mic", "file": "audio/mic.wav", "device": "USB Audio", "sample_rate": 16000, "channels": 1 },
		{ "id": "system", "file": "audio/system.wav", "device": "speakers.monitor", "sample_rate": 16000, "channels": 1 }
	] },
	"captions": "captions.vtt",
	"imports": [ { "file": "imports/zoom-transcript.vtt", "format": "vtt-zoom", "offset_ms": 1800, "matched_words": 2875, "confidence": "high" } ],
	"pauses": [ { "t": 600000, "duration_ms": 45000 } ],
	"annotations": [ { "id": "m1", "kind": "mark", "t": 1392000, "label": "login overlap", "at": [1312, 120] } ],
	"frames": [ { "id": "f07", "t": 1392000, "reason": "mark", "annotations": ["m1"], "file": "frames/f07.png", "words": [4146, 4160] } ]
}
```

`mode` is `walkthrough`, `meeting` or `import`. `video.overlay` replaces PLAN's `video.ink` and covers every agentrec window on screen. Its value is `excluded` or `burned`. `mark` joins `ink`, `box`, `arrow` and `spotlight` as an annotation kind. Its `at` field is set only when the mark was placed with the pointer. `mark` is also a new key-frame reason.

`transcript.json` adds `speakers`, `tracks`, and `track` and `speaker` on segments and words:

```json
{
	"schema": "agentrec.transcript/v1",
	"language": "en",
	"granularity": "word",
	"speakers": [
		{ "id": "you", "label": "You", "source": "mic" },
		{ "id": "priya", "label": "Priya", "source": "import" },
		{ "id": "sam", "label": "Sam", "source": "import" },
		{ "id": "call", "label": "Call", "source": "system" }
	],
	"tracks": [
		{ "id": "mic", "origin": "on_device", "audio": "audio/mic.wav", "engine": "transcribe.cpp 0.6.0", "model": "parakeet-tdt-0.6b-v3" },
		{ "id": "system", "origin": "on_device", "audio": "audio/system.wav", "engine": "transcribe.cpp 0.6.0", "model": "parakeet-tdt-0.6b-v3" },
		{ "id": "import", "origin": "import", "file": "imports/zoom-transcript.vtt", "used_for": "speakers" }
	],
	"segments": [
		{ "start_ms": 1382040, "end_ms": 1386900, "track": "system", "speaker": "priya",
			"text": "So on anything under 768 pixels the login button slides under the search field.", "words": [4120, 4134] },
		{ "start_ms": 1389100, "end_ms": 1391800, "track": "mic", "speaker": "you",
			"text": "Right, I see it. Let me mark that for the agent.", "words": [4135, 4145] }
	],
	"words": [ { "start_ms": 1382040, "end_ms": 1382190, "text": "So", "confidence": 0.93, "track": "system", "speaker": "priya" } ]
}
```

`used_for` is `speakers` when on-device words exist for that audio. It is `text` when the import is the only transcript.

## Default shortcuts

Every global shortcut is one chord plus one key. All of them can be changed in settings.

| Action | macOS | Windows | Linux |
|---|---|---|---|
| Start or stop recording | ⌥⇧Space | Ctrl+Alt+Shift+Space | Ctrl+Alt+Shift+Space |
| Toggle draw mode | ⌥⇧D | Ctrl+Alt+Shift+D | Ctrl+Alt+Shift+D |
| Pause or resume | ⌥⇧P | Ctrl+Alt+Shift+P | Ctrl+Alt+Shift+P |
| Mark this moment | ⌥⇧M | Ctrl+Alt+Shift+M | Ctrl+Alt+Shift+M |
| Show or hide the transcript overlay | ⌥⇧T | Ctrl+Alt+Shift+T | Ctrl+Alt+Shift+T |
| Show the control panel (launch) | ⌥⇧A | Ctrl+Alt+Shift+A | Ctrl+Alt+Shift+A |

These defaults rest on what each OS and its common apps already use:

- Start and stop avoid the letter R, because the OS recorders already own it. Windows uses Win+Shift+R for the Snipping Tool and Win+Alt+R for Game Bar. GNOME uses Ctrl+Alt+Shift+R for its screencast. KDE Spectacle uses Meta+R, Meta+Shift+R and Meta+Alt+R. Space is the biggest key, which helps when you press it blind during a call.
- On macOS, ⌘⇧ collides with app shortcuts and the ⌘⇧3, 4 and 5 screenshot keys. ⌃⌥ is the VoiceOver modifier. ⌥⇧ shadows only rarely typed characters such as Å.
- On Windows and Linux, Ctrl+Shift collides with app shortcuts such as Ctrl+Shift+T and Ctrl+Shift+P. On many European Windows layouts, Ctrl+Alt is AltGr, so Ctrl+Alt plus a letter types a character.

Registration depends on the OS. macOS uses `RegisterEventHotKey`, which needs no Input Monitoring permission. Windows uses `RegisterHotKey`. Linux on X11 uses `XGrabKey`. KDE and GNOME 48+ use the GlobalShortcuts portal, where the desktop asks the user to confirm. Other desktops bind a key to the CLI (`agentrec toggle`, `draw`, `pause`, `mark`, `overlay` or `panel`), which talks to the running app over a local socket. If a shortcut fails to register, the panel says which one and offers to change it.

A global shortcut only works while agentrec runs. To make the A chord launch the app from cold, onboarding turns on the macOS login item or Windows start at sign-in. On Linux it installs an autostart entry and, where there is no portal, a desktop keybinding that runs `agentrec panel`.

## Visual design system

`design/mockups/src/system.css` is the source of truth for tokens and components. The app copies it. The split is simple. App windows use the light Treg base. Things that float over the user's screen are dark. Jev supplies the window chrome, the retro dialogs and the dither art.

| Token | Value | Use |
|---|---|---|
| `paper` | `#F3F3EF` | Window background, with a 1 px dot every 14 px |
| `paper-2` | `#EAEAE4` | Sidebar, inset areas |
| `ink` | `#0E1012` | Text, primary buttons, window border |
| `ink-2` | `#1A1C1F` | Title bars |
| `graphite` | `#575C63` | Secondary text |
| `mint` | `#52EEBF` | Live, on and selected, on dark surfaces |
| `mint-ink` | `#0A8A66` | Mint text on light surfaces, the YOU speaker |
| `rec` | `#FF514D` | Record, stop, default ink colour |
| `amber`, `cyan` | `#FFC53D`, `#22B8F0` | Second and third ink colours. Amber also marks Paused |
| `magenta`, `pink`, `violet`, `sky` | `#E5489A`, `#F287BF`, `#9A7BEA`, `#5EB4E6` | Dither art, and speaker colours for named speakers |

**Type.** All three faces come from the `geist` npm package 1.10.0, under the SIL Open Font License.

- Geist Pixel Square is for headlines (30 to 46 px) and timers, never below 18 px.
- Geist is for UI text at 12 to 15 px, weights 400 to 600.
- Geist Mono is for labels (10.5 px, uppercase, 0.16em tracking), data, paths and the terminal panel.
- The report uses Geist 600 at -0.045em tracking for its large headlines, which is the Jev headline treatment.

**Chrome.** App windows have a 1 px ink border and a 30 px `ink-2` title bar with a mono caption such as `agentrec / review` and square window controls. System messages use the retro dialog, modelled on Jev's news box. It has a grey `#D7D7D2` body, a one-pixel bevel and a 3 px hard shadow. Cards are white with a 14 px radius, a hairline border and a soft shadow. The agent hand-off is Treg's terminal panel: `#050607` outside with an 18 px radius, `#17191C` inside, and a white copy button. Floating overlays are near-black at 94% opacity with a 14 px radius.

**Motifs.**

- The dot grid on the main area.
- A mint glow behind the mark.
- Ordered-dither clouds (4x4 Bayer, 3 px pixels, a nine-colour palette). They appear only in the wallpaper, thumbnails and report headers.
- 12x12 pixel icons drawn at 1x, 2x or 3x.
- 1 px connector lines at 26% ink.
- Pixel level meters made of 4x10 px segments.
- The app mark is the pixel hexagon tile from `design/refs/jt-1.svg`.

There are no fabric, textile, woven or stitched textures. The only motion in v1 is the record dot blinking at 1 Hz and draft words fading in. Text contrast is at least 4.5:1, which is why mint text on light surfaces uses `mint-ink`.

## First reviewable build (overnight, 16 to 17 Dec)

The target is Linux X11 on this machine, so the owner can review it in the morning. macOS stays first for the signed MVP in PLAN.md. Every milestone ends with a check, and the build runs them in order. If a milestone runs past its time box, the build records what blocked it in `BUILD-NOTES.md` and moves on.

**This machine.** Debian 13, 8 cores, 15 GB RAM. The desktop is Xvfb `:12` at 1920x1200 under xfwm4 with the compositor off, viewed through noVNC. Audio is PulseAudio with a null sink `speakers`, its monitor `speakers.monitor`, and a null source `mic`. Installed: ffmpeg 7.1 (with `x11grab` and `pulse`), Rust 1.85.1, Node 24 and gcc, with passwordless sudo. Missing: g++, make, cmake, clang, pkg-config and the WebKitGTK and GTK development packages.

**Layout.**

- `crates/agentrec-core` holds the types, schema, validator, importers, alignment, README and captions writers, and the recorder state machine.
- `crates/agentrec-cli` builds the `agentrec` binary.
- `app/` is the Tauri 2 shell, with vanilla TypeScript and the CSS from `design/mockups/src/system.css`.
- `fixtures/` holds the test data.
- `scripts/` holds the run and test scripts.

**First-build shortcuts, each marked in code as temporary.**

- Capture goes through an ffmpeg subprocess behind the `Capture` trait. It uses `x11grab` for the screen and `pulse` for the mic and `speakers.monitor`. Native PipeWire capture replaces it in PLAN.md's M5.
- Every window is an opaque Tauri window. Without a compositor, draw mode is freeze-and-mark. The ffmpeg subprocess does not hand out frames, so freeze-and-mark takes its still with a one-frame X11 grab (`XGetImage`, or `ffmpeg -f x11grab -frames:v 1`).
- `scripts/run-linux.sh` exports `WEBKIT_DISABLE_DMABUF_RENDERER=1`. WebKitGTK's DMA-BUF renderer is a known cause of blank Tauri windows on machines without a GPU, such as this Xvfb desktop. This is a precaution, not something observed here.
- Transcription uses `transcribe-cpp` 0.6.0 with Parakeet TDT 0.6B v3 on CPU. If that crate does not build within 2 hours, the build switches to `whisper-rs` with `ggml-base.en` and writes the real engine into `transcript.json`. The schema does not change.

| # | Milestone | Check |
|---|---|---|
| B1 | Core types, JSON Schema generated from them, `agentrec validate`, README writer, two hand-made fixture bundles (walkthrough, meeting) | `cargo test` passes, and `agentrec validate` accepts both fixtures |
| B2 | Importers (VTT with Zoom and Teams speakers, SRT, timestamped text), alignment, `captions.vtt`, `agentrec import <video> --transcript <file>`, `agentrec attach <bundle> <file>` | Golden tests per format. An import of a fixture video makes a bundle that validates. Alignment recovers a known 1.8 s offset within 100 ms |
| B3 | Control panel matching mockups a and d: Idle, Library, Processing and Review against fixture bundles, and Copy for agent | Screenshots of the app on `:12` saved next to the mockup PNGs in `build-review/`. `xclip -o` shows the prompt after Copy |
| B4 | Recording: screen, mic and system audio as separate tracks, Countdown, pause and resume, stop | A 20 s recording while a fixture plays into `speakers` gives a non-silent `system.wav`, and the video duration is within 100 ms of the wall clock minus pauses |
| B5 | Final transcription, merge and dedupe, key frames, contact sheet, a full bundle shown in Review | Word error rate on the fixture speech is under 15%, and the bundle validates |
| B6 | Draw mode: freeze-and-mark here, a transparent overlay when a compositor runs, all tools, colours, undo, clear and marks | An `xdotool` script draws a box at known coordinates, and the manifest's `bbox` is within 2 px |
| B7 | Meeting mode: live pass, transcript overlay, capsule meters, the "No call audio" warning | With the fixture call playing, overlay lines appear. The measured latency from speech to committed word is logged |
| B8 | Global shortcuts with `XGrabKey`, and the CLI control commands over a local socket | `xdotool key ctrl+alt+shift+space` starts and then stops a recording |
| B9 | `BUILD-NOTES.md`: path, branch, commands, what works, what does not, and the evidence for each check | The owner can follow it without reading code |

**Test data and hooks.**

- `fixtures/audio/call-2spk.wav` is about 60 s of two voices, made from LibriSpeech test-clean (CC BY 4.0) or espeak-ng.
- `fixtures/transcripts/` holds the matching Zoom VTT, Teams VTT, SRT and timestamped text, with a known offset.
- `fixtures/audio/narration.wav` is the narration sample.
- `scripts/play-fixture-call.sh` plays the call into `speakers`.
- `AGENTREC_FAKE_MIC=<wav>` makes the recorder read a file instead of the mic, because this machine's mic is a null source.

**Out of the overnight build.** macOS and Windows capture, overlays and hotkeys (the core and CLI compile there). Native PipeWire capture, layer-shell and Wayland portals. Signing and installers. Diarization, burned-in captions, trim and redaction. MCP and skill installers. Meeting auto-detection. Settings beyond the shortcut and overlay-layout choices.

### Run and test it on this Linux machine

Install the build dependencies once:

```
sudo apt-get update
sudo apt-get install -y build-essential pkg-config cmake clang libclang-dev \
	libwebkit2gtk-4.1-dev libgtk-3-dev librsvg2-dev libayatana-appindicator3-dev \
	libxdo-dev libssl-dev xdotool xclip
```

Rust 1.85.1 from Debian meets Tauri 2's minimum of 1.77.2. If a dependency asks for a newer compiler, install rustup stable.

Test the build:

1. Open this machine's desktop in noVNC, then open a terminal from the XFCE panel.
2. Open `BUILD-NOTES.md` in the build's checkout. It names the path and the branch.
3. Run `./scripts/run-linux.sh`. It builds on first run, then opens the control panel on `:12`.
4. **Walkthrough.** Start with the Space chord or the button. Within the first seconds, press the D chord, draw a box and an arrow, and press Esc. Speak if you have a mic, or set `AGENTREC_FAKE_MIC=fixtures/audio/narration.wav` before step 3. Stop with the Space chord.
5. Check that Review shows the transcript, both marks on the timeline and in the frames, and a key frame with the box.
6. **Meeting.** Pick Meeting, start, and run `./scripts/play-fixture-call.sh` in a second terminal. Expect lines in the overlay within a few seconds. Press the M chord once, then stop.
7. In Review, use Attach transcript… with `fixtures/transcripts/call-2spk.zoom.vtt`. CALL turns into two names, and the header shows the offset.
8. Use Copy for agent with Claude Code, then paste the command into a terminal in any repo. Ask "what did I mark, and when?" Expect the mark's time and the words around it.
9. Run `agentrec validate ~/Recordings/agentrec/<newest>` and expect it to pass.
10. Run `agentrec import fixtures/video/demo.mp4 --transcript fixtures/transcripts/demo.srt` and open the result in Review.

What will look different here than on a normal desktop:

- Draw mode freezes the screen, because xfwm4 runs without a compositor.
- The capsule and overlay appear in the video, because X11 capture records the whole screen.
- noVNC may swallow some chords. If a chord does nothing, use the capsule buttons or `agentrec toggle`.

### macOS and Windows

The overnight build only records on Linux. On a Mac or a Windows PC, the CLI (`validate`, `import`, `attach`) and the panel's Review and Import work. Recording waits for PLAN.md's M3 and M6.

To get the code there, push this branch from this machine with `git push origin spec/control-panel-meetings` and push the build's branch the same way. This run did not push, and committed nothing to `main`.

| | macOS | Windows |
|---|---|---|
| To build and run what exists | Xcode Command Line Tools, rustup, Node 20+, `brew install ffmpeg` | rustup with MSVC, Visual Studio 2022 Build Tools (C++), Node 20+, ffmpeg on `PATH`. WebView2 ships with Windows 11 |
| For recording later | macOS 15+, Screen Recording and Microphone permission for the app. Use a stable signing identity, because grants are tied to it. Run unsigned builds with `xattr -dr com.apple.quarantine` | Windows 11. The capture border shows in v1. Allow microphone access in Privacy settings. SmartScreen warns on unsigned builds |

## Where this spec changes PLAN.md

- **The first build is Linux X11, not the macOS MVP.** The owner reviews on Linux. The signed macOS MVP keeps its place in PLAN.md's milestones.
- **System audio and live transcription move into v1.** They were "later". The meeting requirement needs both. Final word times still come from the batch pass after stop, as PLAN.md decided.
- **`audio.wav` becomes `audio/mic.wav` and `audio/system.wav`, and `video.ink` becomes `video.overlay`.** The bundle also gains `mode`, `captions`, `imports`, `pauses`, the `mark` kind and the transcript's `speakers` and `tracks`. All of this lands in v1.
- **The first build captures through an ffmpeg subprocess.** It sits behind the same `Capture` trait, and native backends replace it.

## Open questions and defaults

The build proceeds on each default. The owner can overrule any of them.

1. **Consent reminder.** Default: a one-time reminder on the first Meeting recording, then a setting. Alternative: a reminder on every Meeting recording.
2. **Named speakers without an import.** Default: YOU and CALL only in v1. On-device diarization (for example sherpa-onnx) is a later option.
3. **Live transcript in Walkthrough.** Default: off, and on in Meeting.
4. **Transcript overlay in Linux video.** Linux cannot exclude it from capture. Default: it stays visible and is burned in. Alternative: put it on a second display.
5. **Keeping audio tracks.** Default: keep both WAVs, at about 1.9 MB per minute each.
6. **Start and stop key.** Default: Space with the chord. Alternative: R, which clashes with GNOME on Linux.
7. **Mark labels.** Default: no prompt while recording, and you add labels in Review. Alternative: a small label field after the M chord.
8. **Burned-in caption export.** Default: later. `captions.vtt` and the soft subtitle track cover playback now.
9. **Meeting auto-detect**, such as suggesting Meeting mode when a call app is running. Default: later.
10. **Product name.** `agentrec` is still a placeholder.
11. **Platform after Linux.** Default: macOS next, per PLAN.md.
