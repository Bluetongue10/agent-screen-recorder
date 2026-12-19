//! Burns annotations into a frame PNG for captures that exclude the draw overlay.
//! The look mirrors `app/ui/draw.js`.

use crate::model::{Annotation, BBox, InkStyle, Ms, SpotShape};
use anyhow::{Context, Result};
use std::path::Path;
use tiny_skia::{
    BlendMode, Color, FillRule, LineCap, LineJoin, Paint, Path as SkPath, PathBuilder, Pixmap,
    PixmapPaint, Rect, Stroke, Transform,
};

const CORAL: [u8; 3] = [0xFF, 0x51, 0x4D];
const DIM_ALPHA: f32 = 0.45;
const HIGHLIGHTER_ALPHA: f32 = 0.42;
const ARROW_HEAD: f32 = 18.0;
const MARK_WINDOW_MS: Ms = 1500;
const MARK_RADIUS: f32 = 6.0;

/// Drawings show from `t_start` until cleared, so a drawing is visible at its own `t_end`.
pub fn visible_at(a: &Annotation, t: Ms) -> bool {
    if let Annotation::Mark { t: mark_t, at, .. } = a {
        return at.is_some() && t.abs_diff(*mark_t) <= MARK_WINDOW_MS;
    }
    a.stroke().is_some_and(|s| s.t_start <= t && s.t_cleared.is_none_or(|c| t < c))
}

/// A half-open time interval `[start_ms, end_ms)` during which a fixed non-empty
/// set of annotations is visible on the video. `end_ms == None` runs to the end.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OverlaySpan {
    pub start_ms: Ms,
    pub end_ms: Option<Ms>,
    pub annotations: Vec<usize>,
}

/// Split `[0, duration_ms)` into contiguous intervals where the set of drawable
/// annotations visible on the video is constant and non-empty.
pub fn overlay_spans(annotations: &[Annotation], duration_ms: Ms) -> Vec<OverlaySpan> {
    if duration_ms == 0 {
        return vec![];
    }
    let active: Vec<(usize, Ms, Option<Ms>)> = annotations
        .iter()
        .enumerate()
        .filter_map(|(i, a)| match a {
            Annotation::Mark { t, at: Some(_), .. } => {
                if *t >= duration_ms {
                    return None;
                }
                let end = t.saturating_add(MARK_WINDOW_MS);
                Some((i, *t, (end < duration_ms).then_some(end)))
            }
            Annotation::Mark { at: None, .. } => None,
            _ => {
                let s = a.stroke()?;
                if s.t_start >= duration_ms {
                    return None;
                }
                if let Some(c) = s.t_cleared {
                    if c <= s.t_start {
                        return None;
                    }
                }
                let end = s.t_cleared.filter(|&c| c < duration_ms);
                Some((i, s.t_start, end))
            }
        })
        .collect();
    if active.is_empty() {
        return vec![];
    }
    let mut pts: Vec<Ms> = Vec::with_capacity(active.len() * 2);
    for &(_, start, end) in &active {
        pts.push(start);
        if let Some(e) = end {
            pts.push(e);
        }
    }
    pts.sort_unstable();
    pts.dedup();
    let mut out: Vec<OverlaySpan> = vec![];
    for (idx, &a) in pts.iter().enumerate() {
        let b = pts.get(idx + 1).copied();
        let set: Vec<usize> = active
            .iter()
            .filter(|&&(_, s, e)| s <= a && e.is_none_or(|end| a < end))
            .map(|&(i, _, _)| i)
            .collect();
        if set.is_empty() {
            continue;
        }
        if let Some(prev) = out.last_mut() {
            if prev.end_ms == Some(a) && prev.annotations == set {
                prev.end_ms = b;
                continue;
            }
        }
        out.push(OverlaySpan { start_ms: a, end_ms: b, annotations: set });
    }
    out
}

/// Draw `visible` annotations onto `frame` (either a screenshot or a transparent overlay).
pub fn draw_annotations(frame: &mut Pixmap, visible: &[&Annotation]) -> Result<()> {
    let id = Transform::identity();

    let spots: Vec<(SkPath, Paint)> = visible
        .iter()
        .filter_map(|a| match a {
            Annotation::Spotlight { stroke, shape } => Some((spot_path(stroke.bbox, *shape)?, paint(stroke.color.as_deref(), 1.0))),
            _ => None,
        })
        .collect();
    if !spots.is_empty() {
        let mut dim = Pixmap::new(frame.width(), frame.height()).context("allocating dim layer")?;
        dim.fill(Color::from_rgba(0.0, 0.0, 0.0, DIM_ALPHA).unwrap());
        let mut cut = Paint { blend_mode: BlendMode::Clear, ..Paint::default() };
        cut.anti_alias = true;
        for (path, _) in &spots {
            dim.fill_path(path, &cut, FillRule::Winding, id, None);
        }
        frame.draw_pixmap(0, 0, dim.as_ref(), &PixmapPaint::default(), id, None);
        for (path, outline) in &spots {
            frame.stroke_path(path, outline, &line(2.0), id, None);
        }
    }

    for a in visible {
        match a {
            Annotation::Ink { stroke, style, width, points } => {
                let alpha = if *style == InkStyle::Highlighter { HIGHLIGHTER_ALPHA } else { 1.0 };
                let mut pb = PathBuilder::new();
                for (i, [x, y, _]) in points.iter().enumerate() {
                    if i == 0 { pb.move_to(*x as f32, *y as f32) } else { pb.line_to(*x as f32, *y as f32) }
                }
                if let [[x, y, _]] = points.as_slice() {
                    pb.line_to(*x as f32 + 0.1, *y as f32);
                }
                if let Some(path) = pb.finish() {
                    frame.stroke_path(&path, &paint(stroke.color.as_deref(), alpha), &line(*width as f32), id, None);
                }
            }
            Annotation::Box { stroke } => {
                if let Some(rect) = rect(stroke.bbox) {
                    frame.stroke_path(&PathBuilder::from_rect(rect), &paint(stroke.color.as_deref(), 1.0), &line(4.0), id, None);
                }
            }
            Annotation::Arrow { stroke, from, to } => {
                let ink = paint(stroke.color.as_deref(), 1.0);
                let ([fx, fy], [tx, ty]) = (from.map(|v| v as f32), to.map(|v| v as f32));
                let ang = (ty - fy).atan2(tx - fx);
                let mut shaft = PathBuilder::new();
                shaft.move_to(fx, fy);
                shaft.line_to(tx - ang.cos() * ARROW_HEAD * 0.6, ty - ang.sin() * ARROW_HEAD * 0.6);
                let mut head = PathBuilder::new();
                head.move_to(tx, ty);
                for side in [-0.45f32, 0.45] {
                    head.line_to(tx - ARROW_HEAD * (ang + side).cos(), ty - ARROW_HEAD * (ang + side).sin());
                }
                head.close();
                if let Some(path) = shaft.finish() {
                    frame.stroke_path(&path, &ink, &line(4.0), id, None);
                }
                if let Some(path) = head.finish() {
                    frame.fill_path(&path, &ink, FillRule::Winding, id, None);
                }
            }
            Annotation::Spotlight { .. } | Annotation::Mark { .. } => {}
        }
    }

    for a in visible {
        if let Annotation::Mark { at: Some([x, y]), .. } = a {
            if let Some(dot) = PathBuilder::from_circle(*x as f32, *y as f32, MARK_RADIUS) {
                frame.fill_path(&dot, &paint(None, 1.0), FillRule::Winding, id, None);
            }
        }
    }

    Ok(())
}

/// Draw every annotation visible at `t` onto the PNG at `clean`, writing `out`.
pub fn render_frame(clean: &Path, out: &Path, annotations: &[Annotation], t: Ms) -> Result<()> {
    let mut frame = Pixmap::load_png(clean).with_context(|| format!("reading {}", clean.display()))?;
    let visible: Vec<&Annotation> = annotations.iter().filter(|a| visible_at(a, t)).collect();
    draw_annotations(&mut frame, &visible)?;
    frame.save_png(out).with_context(|| format!("writing {}", out.display()))
}

/// Render the selected annotations onto a transparent `width`×`height` RGBA PNG
/// for compositing onto a video stream.
pub fn render_overlay(width: u32, height: u32, annotations: &[Annotation], indices: &[usize], out: &Path) -> Result<()> {
    let mut layer = Pixmap::new(width, height).with_context(|| format!("allocating {width}x{height} overlay layer"))?;
    let visible: Vec<&Annotation> = indices.iter().filter_map(|&i| annotations.get(i)).collect();
    draw_annotations(&mut layer, &visible)?;
    layer.save_png(out).with_context(|| format!("writing {}", out.display()))
}

fn rect([x, y, w, h]: BBox) -> Option<Rect> {
    Rect::from_xywh(x as f32, y as f32, w as f32, h as f32)
}

fn spot_path(bbox: BBox, shape: SpotShape) -> Option<SkPath> {
    match shape {
        SpotShape::Rect => rect(bbox).map(PathBuilder::from_rect),
        SpotShape::Ellipse => PathBuilder::from_oval(rect(bbox)?),
    }
}

fn paint(hex: Option<&str>, alpha: f32) -> Paint<'static> {
    let [r, g, b] = hex.and_then(parse_hex).unwrap_or(CORAL);
    let mut p = Paint::default();
    p.set_color_rgba8(r, g, b, (alpha * 255.0).round() as u8);
    p.anti_alias = true;
    p
}

fn parse_hex(s: &str) -> Option<[u8; 3]> {
    let hex = s.strip_prefix('#').filter(|h| h.len() == 6 && h.bytes().all(|c| c.is_ascii_hexdigit()))?;
    let n = u32::from_str_radix(hex, 16).ok()?;
    Some([(n >> 16) as u8, (n >> 8) as u8, n as u8])
}

fn line(width: f32) -> Stroke {
    Stroke { width, line_cap: LineCap::Round, line_join: LineJoin::Round, ..Stroke::default() }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::Stroke as Drawn;

    const GREY: [u8; 3] = [128, 128, 128];
    const W: u32 = 160;
    const H: u32 = 120;

    fn drawn(color: &str, bbox: BBox, t_start: Ms, t_cleared: Option<Ms>) -> Drawn {
        Drawn { id: "a".into(), t_start, t_end: t_start + 100, t_cleared, color: Some(color.into()), bbox }
    }

    fn render(name: &str, anns: &[Annotation], t: Ms) -> Pixmap {
        let dir = std::env::temp_dir().join(format!("showtell-ink-{}-{name}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let (clean, out) = (dir.join("clean.png"), dir.join("out.png"));
        let mut grey = Pixmap::new(W, H).unwrap();
        grey.fill(Color::from_rgba8(GREY[0], GREY[1], GREY[2], 255));
        grey.save_png(&clean).unwrap();
        render_frame(&clean, &out, anns, t).unwrap();
        let frame = Pixmap::load_png(&out).unwrap();
        std::fs::remove_dir_all(&dir).unwrap();
        frame
    }

    fn rgb(p: &Pixmap, x: u32, y: u32) -> [u8; 3] {
        let c = p.pixel(x, y).unwrap();
        [c.red(), c.green(), c.blue()]
    }

    fn untouched(p: &Pixmap) -> bool {
        (0..H).all(|y| (0..W).all(|x| rgb(p, x, y) == GREY))
    }

    #[test]
    fn draws_box_arrow_and_pen_in_their_colours() {
        let anns = [
            Annotation::Box { stroke: drawn("#FF514D", [20, 20, 60, 40], 0, None) },
            Annotation::Arrow { stroke: drawn("#22B8F0", [20, 80, 120, 0], 0, None), from: [20, 80], to: [140, 80] },
            Annotation::Ink { stroke: drawn("#FFC53D", [20, 100, 120, 0], 0, None), style: InkStyle::Pen, width: 4, points: vec![[20, 100, 0], [140, 100, 50]] },
        ];
        let out = render("shapes", &anns, 100);
        assert_eq!((out.width(), out.height()), (W, H), "same size as the clean frame");
        assert_eq!(rgb(&out, 20, 40), [0xFF, 0x51, 0x4D], "box edge");
        assert_eq!(rgb(&out, 50, 40), GREY, "box interior");
        assert_eq!(rgb(&out, 60, 80), [0x22, 0xB8, 0xF0], "arrow shaft");
        assert_eq!(rgb(&out, 132, 80), [0x22, 0xB8, 0xF0], "arrow head");
        assert_eq!(rgb(&out, 80, 100), [0xFF, 0xC5, 0x3D], "pen stroke");
        assert_eq!(rgb(&out, 80, 110), GREY, "beside the pen stroke");
    }

    #[test]
    fn highlighter_blends_with_the_frame() {
        let ink = Annotation::Ink { stroke: drawn("#FFC53D", [20, 60, 120, 0], 0, None), style: InkStyle::Highlighter, width: 12, points: vec![[20, 60, 0], [140, 60, 50]] };
        let [r, _, b] = rgb(&render("highlighter", &[ink], 100), 80, 60);
        assert!(r > GREY[0] && r < 0xFF && b < GREY[0] && b > 0x3D, "partly transparent, got r={r} b={b}");
    }

    #[test]
    fn spotlight_dims_only_outside() {
        let spot = Annotation::Spotlight { stroke: drawn("#22B8F0", [40, 30, 80, 60], 0, None), shape: SpotShape::Ellipse };
        let out = render("spot", &[spot], 100);
        assert_eq!(rgb(&out, 80, 60), GREY, "inside the spotlight");
        assert!(rgb(&out, 5, 5)[0] < GREY[0] - 40, "outside the spotlight is dimmed");
        assert!(rgb(&out, 42, 32)[0] < GREY[0] - 40, "ellipse corner is outside");
    }

    #[test]
    fn cleared_and_future_drawings_leave_the_frame_alone() {
        let cleared = Annotation::Box { stroke: drawn("#FF514D", [20, 20, 60, 40], 0, Some(500)) };
        let future = Annotation::Box { stroke: drawn("#FF514D", [20, 20, 60, 40], 2000, None) };
        assert!(untouched(&render("cleared", &[cleared], 500)));
        assert!(untouched(&render("future", &[future], 1000)));
    }

    #[test]
    fn marks_show_near_their_time() {
        let mark = Annotation::Mark { id: "m".into(), t: 1000, label: None, at: Some([80, 60]) };
        assert_eq!(rgb(&render("mark-on", std::slice::from_ref(&mark), 2500), 80, 60), CORAL);
        assert!(untouched(&render("mark-off", &[mark], 2501)));
    }

    #[test]
    fn visibility_window() {
        let a = Annotation::Box { stroke: drawn("#FF514D", [0, 0, 10, 10], 100, Some(300)) };
        assert!(!visible_at(&a, 99));
        assert!(visible_at(&a, 100));
        assert!(visible_at(&a, 200), "visible at its own t_end");
        assert!(!visible_at(&a, 300));
        let unplaced = Annotation::Mark { id: "m".into(), t: 0, label: None, at: None };
        assert!(!visible_at(&unplaced, 0));
    }

    #[test]
    fn overlay_spans_split_and_skip_unplaced_marks() {
        let anns = [
            Annotation::Box { stroke: drawn("#FF514D", [10, 10, 40, 30], 1000, None) },
            Annotation::Mark { id: "m1".into(), t: 2000, label: None, at: Some([50, 50]) },
            Annotation::Mark { id: "m2".into(), t: 2500, label: None, at: None },
        ];
        assert_eq!(
            overlay_spans(&anns, 5000),
            vec![
                OverlaySpan { start_ms: 1000, end_ms: Some(2000), annotations: vec![0] },
                OverlaySpan { start_ms: 2000, end_ms: Some(3500), annotations: vec![0, 1] },
                OverlaySpan { start_ms: 3500, end_ms: None, annotations: vec![0] },
            ]
        );
    }

    #[test]
    fn overlay_spans_handle_clears_gaps_and_end_of_video() {
        let anns = [
            Annotation::Box { stroke: drawn("#FF514D", [10, 10, 40, 30], 500, Some(1500)) },
            Annotation::Box { stroke: drawn("#22B8F0", [20, 20, 40, 30], 500, Some(500)) }, // zero-length
            Annotation::Mark { id: "m1".into(), t: 4000, label: None, at: Some([80, 60]) },
        ];
        assert_eq!(
            overlay_spans(&anns, 5000),
            vec![
                OverlaySpan { start_ms: 500, end_ms: Some(1500), annotations: vec![0] },
                OverlaySpan { start_ms: 4000, end_ms: None, annotations: vec![2] },
            ]
        );
        assert!(overlay_spans(&anns, 0).is_empty());
    }

    #[test]
    fn render_overlay_writes_transparent_layer_with_shapes_and_spotlights() {
        let dir = std::env::temp_dir().join(format!("showtell-ink-ov-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let out = dir.join("ov.png");
        let anns = [
            Annotation::Spotlight { stroke: drawn("#22B8F0", [40, 30, 80, 60], 0, None), shape: SpotShape::Rect },
            Annotation::Box { stroke: drawn("#FF514D", [50, 40, 40, 30], 0, None) },
        ];
        render_overlay(W, H, &anns, &[0, 1], &out).unwrap();
        let p = Pixmap::load_png(&out).unwrap();
        assert_eq!(p.pixel(60, 55).unwrap().alpha(), 0, "inside spotlight and box is transparent");
        let outside = p.pixel(5, 5).unwrap();
        assert!(outside.alpha() > 90 && outside.alpha() < 140, "outside spotlight is ~45% dimmed, got {}", outside.alpha());
        let edge = p.pixel(50, 55).unwrap().demultiply();
        assert_eq!([edge.red(), edge.green(), edge.blue(), edge.alpha()], [0xFF, 0x51, 0x4D, 255], "box edge is opaque coral");
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
