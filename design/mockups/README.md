# Control panel mockups

These are static HTML mockups of the agentrec control panel and overlays. They use the visual language that `SPEC.md` describes under "Visual design system". Open `index.html` to see every screen.

## Build

```
python3 design/mockups/tools/gen_assets.py   # only when icons or dither art change
python3 design/mockups/build.py              # every screen, index.html and reports/spec.html
python3 design/mockups/build.py c-meeting    # one screen: self-contained HTML and PNG only
```

`build.py` needs Python 3 with Pillow and `google-chrome` on `PATH`. It writes:

- `design/mockups/<screen>.html`. The screen as one self-contained file, with CSS, fonts and images inlined.
- `design/mockups/png/<screen>.png`. A headless Chrome screenshot at 2x device scale.
- `design/mockups/index.html` and `reports/spec.html`. Both embed every screenshot.

## Layout

| Path | What it holds |
|---|---|
| `src/system.css` | Design tokens and shared components. Every screen links it |
| `src/assets/icons.css` | 12x12 pixel icons, generated. Use `<span class="i i-NAME"></span>`, and add `x2` for 24 px |
| `src/assets/clouds-*.png` | Dithered cloud art, generated. Use the `.clouds` or `.clouds-band` classes |
| `src/assets/logo.svg` | The app mark, copied from `design/refs/jt-1.svg` |
| `src/fonts/` | Geist, Geist Mono and Geist Pixel Square, under the SIL Open Font License |
| `src/<screen>.html` | One screen. `<meta name="mockup-size" content="WxH">` sets the viewport |
| `tools/gen_assets.py` | Generates the icons and the dither art with fixed seeds |

## Rules for a screen

- Link `system.css` and use its tokens and components. Put screen-only CSS in the screen's own `<style>` block.
- Use Geist Pixel for headlines and timers, Geist Mono for labels and data, and Geist for everything else.
- Use the pixel icons from `icons.css`. Draw any other glyph as inline SVG with `shape-rendering="crispEdges"`.
- Show the Linux shortcuts (`Ctrl Alt Shift` + key), because the first build is Linux.
- Keep text on one line unless it is meant to wrap. Check the PNG for clipped or wrapped labels before you finish.
