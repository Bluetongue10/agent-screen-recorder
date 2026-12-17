use anyhow::{bail, Context, Result};
use std::path::Path;
use std::process::{Command, Stdio};

pub struct Probe {
    pub duration_ms: u64,
    pub width: u32,
    pub height: u32,
    pub fps: u32,
    pub has_audio: bool,
}

/// The AAC encoder. On macOS, Apple's AudioToolbox encoder: Homebrew's ffmpeg
/// 9.1 native `aac` encoder spun at 100% CPU on a 16 kHz mono track in CI.
pub const AAC: &str = if cfg!(target_os = "macos") { "aac_at" } else { "aac" };

pub fn run(args: &[&str]) -> Result<()> {
    let out = Command::new("ffmpeg")
        .args(["-hide_banner", "-loglevel", "error", "-y"])
        .args(args)
        .stdin(Stdio::null())
        .output()
        .context("ffmpeg not found on PATH")?;
    if !out.status.success() {
        bail!("ffmpeg {}: {}", args.join(" "), String::from_utf8_lossy(&out.stderr).trim());
    }
    Ok(())
}

fn ffprobe_json(args: &[&str]) -> Result<serde_json::Value> {
    let out = Command::new("ffprobe")
        .args(["-v", "error", "-of", "json"])
        .args(args)
        .output()
        .context("ffprobe not found on PATH")?;
    if !out.status.success() {
        bail!("ffprobe {}: {}", args.join(" "), String::from_utf8_lossy(&out.stderr).trim());
    }
    Ok(serde_json::from_slice(&out.stdout)?)
}

pub fn probe(video: &Path) -> Result<Probe> {
    let v = ffprobe_json(&[
        "-show_entries",
        "stream=codec_type,width,height,avg_frame_rate:format=duration",
        &video.to_string_lossy(),
    ])?;
    let streams = v["streams"].as_array().cloned().unwrap_or_default();
    let vs = streams
        .iter()
        .find(|s| s["codec_type"] == "video")
        .with_context(|| format!("{} has no video stream", video.display()))?;
    let fps = vs["avg_frame_rate"]
        .as_str()
        .and_then(|r| {
            let (n, d) = r.split_once('/')?;
            let (n, d): (f64, f64) = (n.parse().ok()?, d.parse().ok()?);
            (d > 0.0).then(|| (n / d).round() as u32)
        })
        .unwrap_or(30);
    let duration: f64 = v["format"]["duration"].as_str().and_then(|d| d.parse().ok()).unwrap_or(0.0);
    Ok(Probe {
        duration_ms: (duration * 1000.0).round() as u64,
        width: vs["width"].as_u64().unwrap_or(0) as u32,
        height: vs["height"].as_u64().unwrap_or(0) as u32,
        fps,
        has_audio: streams.iter().any(|s| s["codec_type"] == "audio"),
    })
}

/// First and last packet pts of one stream, in seconds, as stored in the file.
pub fn stream_span(file: &Path, stream: &str) -> Result<Option<(f64, f64)>> {
    let v = ffprobe_json(&["-select_streams", stream, "-show_entries", "packet=pts_time", &file.to_string_lossy()])?;
    let pts: Vec<f64> = v["packets"]
        .as_array()
        .map(|a| a.iter().filter_map(|p| p["pts_time"].as_str()?.parse().ok()).collect())
        .unwrap_or_default();
    let first = pts.iter().cloned().fold(f64::INFINITY, f64::min);
    let last = pts.iter().cloned().fold(f64::NEG_INFINITY, f64::max);
    Ok(first.is_finite().then_some((first, last)))
}

pub fn extract_frame(video: &Path, t_ms: u64, out_png: &Path) -> Result<()> {
    let t = format!("{:.3}", t_ms as f64 / 1000.0);
    run(&["-ss", &t, "-i", &video.to_string_lossy(), "-frames:v", "1", "-update", "1", &out_png.to_string_lossy()])
}

/// Copy every stream of `video_in` and add `vtt` as a mov_text subtitle track.
pub fn mux_subtitles(video_in: &Path, vtt: &Path, out_mp4: &Path) -> Result<()> {
    run(&[
        "-i",
        &video_in.to_string_lossy(),
        "-i",
        &vtt.to_string_lossy(),
        "-map",
        "0",
        "-map",
        "1:0",
        "-c",
        "copy",
        "-c:s",
        "mov_text",
        "-metadata:s:s:0",
        "language=eng",
        &out_mp4.to_string_lossy(),
    ])
}

/// 16 kHz mono s16le WAV with a plain 44-byte header.
pub fn to_wav16k(input: &Path, stream: &str, out_wav: &Path) -> Result<()> {
    run(&[
        "-i",
        &input.to_string_lossy(),
        "-map",
        stream,
        "-ac",
        "1",
        "-ar",
        "16000",
        "-c:a",
        "pcm_s16le",
        "-map_metadata",
        "-1",
        "-fflags",
        "+bitexact",
        &out_wav.to_string_lossy(),
    ])
}

pub fn read_wav16k(path: &Path) -> Result<Vec<f32>> {
    let b = std::fs::read(path).with_context(|| format!("read {}", path.display()))?;
    let data = find_data_chunk(&b).with_context(|| format!("{} is not a PCM WAV", path.display()))?;
    Ok(data.chunks_exact(2).map(|c| i16::from_le_bytes([c[0], c[1]]) as f32 / 32768.0).collect())
}

fn find_data_chunk(b: &[u8]) -> Option<&[u8]> {
    if b.len() < 12 || &b[0..4] != b"RIFF" {
        return None;
    }
    let mut i = 12;
    while i + 8 <= b.len() {
        let len = u32::from_le_bytes([b[i + 4], b[i + 5], b[i + 6], b[i + 7]]) as usize;
        if &b[i..i + 4] == b"data" {
            return Some(&b[i + 8..(i + 8 + len).min(b.len())]);
        }
        i += 8 + len + (len & 1);
    }
    None
}

/// RMS level of `pcm[from..to]` in dBFS.
pub fn rms_db(pcm: &[f32]) -> f32 {
    if pcm.is_empty() {
        return -120.0;
    }
    let ms = pcm.iter().map(|s| s * s).sum::<f32>() / pcm.len() as f32;
    10.0 * ms.max(1e-12).log10()
}
