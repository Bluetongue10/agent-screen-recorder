# <img src="assets/logo/jt-1.svg" width="44" alt=""> agentrec

Record your display, narrate a walkthrough, or capture both sides of a meeting. Draw on the frozen screen and mark moments while recording. Review the video, transcript, and key frames together, then use **Copy for agent** to share a local bundle path and task.

## Run on Linux X11

See [the build notes](BUILD-NOTES.md) for dependencies, fixture audio, and test results. Start the app with `./scripts/run-linux.sh`. On first use, the app downloads the transcription model. Recordings stay in `~/Recordings/agentrec`.

While drawing, use **B** for a box, **A** for an arrow, **P** for pen, **H** for highlighter, and **S** for spotlight. Press **Esc** to return to the live display.

## Shortcuts

These work from any app. The defaults are:

| Action | Linux | macOS |
| --- | --- | --- |
| Start or stop recording | Ctrl+Alt+Shift+Space | ⌃⌥⇧Space |
| Draw | Ctrl+Alt+Shift+D | ⌃⌥⇧D |
| Pause or resume | Ctrl+Alt+Shift+P | ⌃⌥⇧P |
| Mark this moment | Ctrl+Alt+Shift+M | ⌃⌥⇧M |
| Show or hide the live transcript | Ctrl+Alt+Shift+T | ⌃⌥⇧T |
| Open the control panel | Ctrl+Alt+Shift+A | ⌃⌥⇧A |

To change them, click **Edit** in the Shortcuts bar at the bottom of the control panel. Click **Record** and press the new keys, or type them, for example `Ctrl+Alt+K` or `Cmd+Shift+K`. Click **Save** to use them at once. **Reset to defaults** fills in the table above, and **Save** applies it.

A shortcut needs Ctrl, Alt or Super (⌃ or ⌘ on a Mac) so that it does not get in the way of typing. Function keys work alone. Two actions cannot share a shortcut. If the system refuses a shortcut, usually because another app holds it, the editor says so and the old one keeps working. If that happens to a saved shortcut when agentrec starts, the Shortcuts bar marks it "not working".

The choices are saved under `shortcuts` in `settings.json`, in `~/.config/agentrec` on Linux and `~/Library/Application Support/agentrec` on macOS.

## Run on macOS

agentrec runs on macOS 13 or later. CI builds it for Apple Silicon. You need Homebrew's ffmpeg: `brew install ffmpeg`.

**Install the CI build.** Each green run of the `build` workflow on `build/macos` uploads the artifact `agentrec-macos-arm64`, which holds `agentrec_0.1.0_aarch64.dmg` and a zipped `agentrec.app`. With [gh](https://cli.github.com) signed in, `scripts/run-macos.sh` downloads the newest one, copies the app to `~/Applications`, clears the quarantine flag and opens it. To install a .dmg you downloaded from the run page yourself, use `scripts/run-macos.sh --dmg ~/Downloads/agentrec_0.1.0_aarch64.dmg`.

**Build from source.** Install the Xcode Command Line Tools (`xcode-select --install`), Rust from rustup.rs and the Homebrew packages, then run the script:

```
brew install ffmpeg cmake node
scripts/run-macos.sh --source
```

This runs `cargo build --release --workspace` and `npx @tauri-apps/cli@2 build --bundles app`. It installs the app to `~/Applications` and links the `agentrec` CLI into `~/.local/bin`.

**Open an unsigned build.** CI signs the app ad hoc and does not notarize it. The script clears the quarantine flag for you. If you copy the app by hand, either right-click it in Finder and choose **Open**, or run `xattr -dr com.apple.quarantine ~/Applications/agentrec.app`.

**Grant access.** On first run the panel lists anything still missing and has buttons that open the right System Settings pane.
- Screen Recording. Turn on agentrec under Privacy & Security > Screen Recording, then quit and reopen agentrec. macOS applies this permission only after a restart.
- Microphone. Click **Allow access** in the panel, or turn on agentrec under Privacy & Security > Microphone.
- ffmpeg. If the panel says ffmpeg is missing, run `brew install ffmpeg` and click **Check again**.

On first use, the app downloads the transcription model (740 MB) to `~/Library/Application Support/agentrec/models`. Settings live in the same folder. Recordings stay in `~/Recordings/agentrec`, the same place as on Linux, so the CLI and docs read the same on both.

agentrec leaves its own windows (panel, capsule, live transcript, draw toolbar) out of the capture, then composites your drawings and placed marks onto `video.mp4` during processing (manifest `"overlay": "composited"`). Key frames keep both inked (`frames/fNN.png`) and clean (`frames/fNN.clean.png`) copies. You can pick **Native**, **1080p** (default), or **720p** in the Screen card or pass `--resolution` to `agentrec record`.

### Manual test on a Mac

These steps use the default [shortcuts](#shortcuts).

Walkthrough:
1. Open agentrec, grant access, and keep Walkthrough selected. Put a full-screen app such as Safari on the display.
2. Press ⌃⌥⇧Space. After the countdown the capsule floats at the top, above the full-screen app.
3. Press ⌃⌥⇧D. The screen dims slightly and the pointer becomes a crosshair. Draw a box (B), an arrow (A), a pen stroke (P), a highlight (H) and a spotlight (S). Press M over a spot to mark it, then Esc. Clicks now reach the app below again.
4. Talk for a few seconds, press ⌃⌥⇧P twice to pause and resume, then ⌃⌥⇧Space to stop.
5. Review opens. Check that `video.mp4` shows your drawings and marks without the capsule, panel or live transcript, that frame f02 shows your drawings in the right places, and that the transcript has your words as YOU.
6. Click **Copy for agent**, then paste into a terminal with `pbpaste`.

Meeting:
1. Pick Meeting and start. Play a video call or any video with speech.
2. CALL lines appear in the transcript overlay within a few seconds, and YOU lines when you talk. ⌃⌥⇧T hides and shows the overlay.
3. Mute the call for 10 seconds. The capsule shows "No call audio".
4. Stop. Review shows YOU and CALL rows, and `agentrec validate ~/Recordings/agentrec/<bundle>` prints `ok`.

Shortcuts:
1. Click **Edit** in the Shortcuts bar, then **Record** beside draw. Press ⇧⌘K and click **Save**. The bar and the hint under **Start recording** show ⇧⌘K.
2. Start recording in another app. ⇧⌘K opens the draw surface and ⌃⌥⇧D does nothing.
3. Quit and reopen agentrec. ⇧⌘K is still set. Use **Reset to defaults** and **Save** to go back.

The [Pixel pulse artwork](assets/logo/) includes the original JT-1 icon and its recording animation.
