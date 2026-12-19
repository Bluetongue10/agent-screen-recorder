use showtell_core::{ink, Annotation};
use showtell_media::ffmpeg;
use std::path::Path;

#[test]
fn ink_lands_on_a_frame_that_ffmpeg_extracted() {
    let dir = std::env::temp_dir().join(format!("showtell-ink-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let video = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/video/demo.mp4");
    let clean = dir.join("f01.clean.png");
    let inked = dir.join("f01.png");
    ffmpeg::extract_frame(&video, 1000, &clean).unwrap();
    let boxed: Annotation = serde_json::from_value(serde_json::json!({
        "kind": "box", "id": "a1", "color": "#22B8F0", "bbox": [100, 100, 300, 200],
        "t_start": 500, "t_end": 1000, "t_cleared": null
    }))
    .unwrap();
    ink::render_frame(&clean, &inked, &[boxed], 1000).unwrap();
    let out = image_rgb(&inked, 100, 200);
    assert_eq!(out, [0x22, 0xB8, 0xF0], "the box's left edge is drawn in its colour");
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn annotations_composite_onto_video_only_while_visible() {
    let dir = std::env::temp_dir().join(format!("showtell-composite-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let video = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/video/demo.mp4");
    let probe = ffmpeg::probe(&video).unwrap();
    let anns: Vec<Annotation> = vec![
        serde_json::from_value(serde_json::json!({
            "kind": "box", "id": "a1", "color": "#22B8F0", "bbox": [100, 150, 300, 200],
            "t_start": 500, "t_end": 800, "t_cleared": 2000
        }))
        .unwrap(),
        serde_json::from_value(serde_json::json!({
            "kind": "mark", "id": "m1", "t": 1000, "at": [500, 300]
        }))
        .unwrap(),
    ];
    let spans = ink::overlay_spans(&anns, probe.duration_ms);
    let mut grouped: Vec<(Vec<usize>, Vec<(u64, Option<u64>)>)> = vec![];
    for span in &spans {
        if let Some((_, ranges)) = grouped.iter_mut().find(|(a, _)| *a == span.annotations) {
            ranges.push((span.start_ms, span.end_ms));
        } else {
            grouped.push((span.annotations.clone(), vec![(span.start_ms, span.end_ms)]));
        }
    }
    let mut layers = vec![];
    for (i, (indices, ranges)) in grouped.iter().enumerate() {
        let png = dir.join(format!("ov-{i:03}.png"));
        ink::render_overlay(probe.width, probe.height, &anns, indices, &png).unwrap();
        layers.push((png, ffmpeg::enable_expr(ranges)));
    }
    let vtt = dir.join("captions.vtt");
    std::fs::write(&vtt, "WEBVTT\n\n00:00:00.500 --> 00:00:02.000\n<v You>Look at this box.\n").unwrap();
    let out_mp4 = dir.join("video.mp4");
    ffmpeg::composite_and_mux_subtitles(&video, &vtt, &layers, &out_mp4).unwrap();

    let out_probe = ffmpeg::probe(&out_mp4).unwrap();
    assert_eq!((out_probe.width, out_probe.height), (probe.width, probe.height));
    assert!(out_probe.has_audio, "audio stream preserved");

    let sample = |name: &str, t_ms: u64, x: u32, y: u32| {
        let p = dir.join(format!("{name}.png"));
        ffmpeg::extract_frame(&out_mp4, t_ms, &p).unwrap();
        image_rgb(&p, x, y)
    };
    let is_bg = |[r, g, b]: [u8; 3]| r > 220 && g > 220 && b > 220;
    let is_cyan = |[r, g, b]: [u8; 3]| r < 90 && g > 140 && b > 200;
    let is_coral = |[r, g, b]: [u8; 3]| r > 200 && g < 120 && b < 120;

    // t=200ms: before box (500ms) and mark (1000ms)
    let before_box = sample("t0200", 200, 100, 250);
    assert!(is_bg(before_box), "before t_start, box pixel should be background, got {before_box:?}");

    // t=1200ms: both box [500, 2000) and mark [1000, 2500) are visible
    let during_box = sample("t1200-box", 1200, 100, 250);
    let during_mark = sample("t1200-mark", 1200, 500, 300);
    assert!(is_cyan(during_box), "during box window, left edge should be cyan, got {during_box:?}");
    assert!(is_coral(during_mark), "during mark window, mark center should be coral, got {during_mark:?}");

    // t=2200ms: box cleared at 2000ms, mark still visible until 2500ms
    let after_box = sample("t2200-box", 2200, 100, 250);
    let still_mark = sample("t2200-mark", 2200, 500, 300);
    assert!(is_bg(after_box), "after t_cleared, box should be gone, got {after_box:?}");
    assert!(is_coral(still_mark), "mark should still show at t=2200ms, got {still_mark:?}");

    // t=3000ms: mark expired at 2500ms
    let after_mark = sample("t3000-mark", 3000, 500, 300);
    assert!(is_bg(after_mark), "after mark window, mark should be gone, got {after_mark:?}");

    std::fs::remove_dir_all(&dir).unwrap();
}

fn image_rgb(png: &Path, x: u32, y: u32) -> [u8; 3] {
    let p = tiny_skia::Pixmap::load_png(png).unwrap();
    let c = p.pixel(x, y).unwrap().demultiply();
    [c.red(), c.green(), c.blue()]
}
