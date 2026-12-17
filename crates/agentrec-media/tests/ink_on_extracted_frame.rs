use agentrec_core::{ink, Annotation};
use agentrec_media::ffmpeg;
use std::path::Path;

#[test]
fn ink_lands_on_a_frame_that_ffmpeg_extracted() {
    let dir = std::env::temp_dir().join(format!("agentrec-ink-{}", std::process::id()));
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

fn image_rgb(png: &Path, x: u32, y: u32) -> [u8; 3] {
    let p = tiny_skia::Pixmap::load_png(png).unwrap();
    let c = p.pixel(x, y).unwrap().demultiply();
    [c.red(), c.green(), c.blue()]
}
