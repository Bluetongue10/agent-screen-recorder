//! TEMPORARY (first build): capture through an ffmpeg subprocess using x11grab
//! and PulseAudio. Native PipeWire capture replaces this in PLAN.md's M5.

use anyhow::{bail, Context, Result};
use serde::{Deserialize, Serialize};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

const FAKE_MIC_SINK: &str = "agentrec_fakemic";

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CaptureConfig {
    pub display: String,
    pub width: u32,
    pub height: u32,
    pub fps: u32,
    /// PulseAudio source for the mic.
    pub mic: String,
    pub mic_label: String,
    /// `AGENTREC_FAKE_MIC`: a file played in real time into a null sink whose
    /// monitor is the mic, so the test path is the real capture path.
    #[serde(default)]
    pub fake_mic: Option<PathBuf>,
    /// PulseAudio monitor source for system audio, e.g. `speakers.monitor`.
    pub system: Option<String>,
}

impl CaptureConfig {
    pub fn from_env(system_audio: bool) -> Result<Self> {
        let display = std::env::var("DISPLAY").unwrap_or_else(|_| ":0".into());
        let (width, height) = display_size(&display).unwrap_or((1920, 1080));
        let fake_mic = match std::env::var_os("AGENTREC_FAKE_MIC") {
            Some(p) => Some(std::fs::canonicalize(&p).with_context(|| format!("AGENTREC_FAKE_MIC {:?}", p))?),
            None => None,
        };
        let (mic, mic_label) = match &fake_mic {
            Some(p) => (format!("{FAKE_MIC_SINK}.monitor"), format!("file:{}", p.file_name().unwrap_or_default().to_string_lossy())),
            None => {
                let src = pactl_default("Default Source").unwrap_or_else(|| "default".into());
                (src.clone(), src)
            }
        };
        let system = system_audio.then(|| format!("{}.monitor", pactl_default("Default Sink").unwrap_or_else(|| "@DEFAULT_SINK@".into())));
        Ok(CaptureConfig { display, width, height, fps: 30, mic, mic_label, fake_mic, system })
    }
}

/// Create the fake-mic null sink once, keeping the user's default sink.
fn ensure_fake_mic_sink() -> Result<()> {
    let sinks = Command::new("pactl").args(["list", "short", "sinks"]).output().context("pactl")?;
    if String::from_utf8_lossy(&sinks.stdout).split_whitespace().any(|w| w == FAKE_MIC_SINK) {
        return Ok(());
    }
    let default = pactl_default("Default Sink");
    let st = Command::new("pactl")
        .args(["load-module", "module-null-sink", &format!("sink_name={FAKE_MIC_SINK}"), "sink_properties=device.description=agentrec-fake-mic"])
        .stdout(Stdio::null())
        .status()?;
    anyhow::ensure!(st.success(), "pactl could not create the {FAKE_MIC_SINK} sink");
    if let Some(d) = default {
        let _ = Command::new("pactl").args(["set-default-sink", &d]).status();
    }
    Ok(())
}

pub fn wall_us() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_micros() as u64).unwrap_or(0)
}

pub fn display_size(display: &str) -> Option<(u32, u32)> {
    let out = Command::new("xdpyinfo").args(["-display", display]).output().ok()?;
    let s = String::from_utf8_lossy(&out.stdout);
    let dims = s.lines().find(|l| l.trim_start().starts_with("dimensions:"))?;
    let wh = dims.split_whitespace().nth(1)?;
    let (w, h) = wh.split_once('x')?;
    Some((w.parse().ok()?, h.parse().ok()?))
}

fn pactl_default(key: &str) -> Option<String> {
    let out = Command::new("pactl").arg("info").output().ok()?;
    String::from_utf8_lossy(&out.stdout)
        .lines()
        .find_map(|l| l.strip_prefix(&format!("{key}: ")).map(|s| s.trim().to_string()))
}

/// The files one capture segment writes.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SegmentFiles {
    pub video: PathBuf,
    pub live_mic: PathBuf,
    pub live_system: Option<PathBuf>,
}

impl SegmentFiles {
    pub fn in_dir(dir: &Path, index: usize, system: bool) -> Self {
        SegmentFiles {
            video: dir.join(format!("seg-{index:03}.mkv")),
            live_mic: dir.join(format!("live-mic-{index:03}.raw")),
            live_system: system.then(|| dir.join(format!("live-system-{index:03}.raw"))),
        }
    }
}

/// Screen, mic and system audio as separate tracks on one wall clock.
pub trait Capture: Send {
    fn start_segment(&mut self, files: &SegmentFiles) -> Result<()>;
    fn stop_segment(&mut self) -> Result<()>;
}

pub struct FfmpegCapture {
    pub cfg: CaptureConfig,
    child: Option<Child>,
    fake_mic_player: Option<Child>,
    log: PathBuf,
}

impl FfmpegCapture {
    pub fn new(cfg: CaptureConfig, log: PathBuf) -> Self {
        FfmpegCapture { cfg, child: None, fake_mic_player: None, log }
    }

    fn args(&self, f: &SegmentFiles) -> Vec<String> {
        let c = &self.cfg;
        let mut a: Vec<String> = vec!["-hide_banner".into(), "-loglevel".into(), "warning".into(), "-y".into()];
        let s = |v: &str| v.to_string();
        a.extend([
            s("-thread_queue_size"), s("1024"), s("-f"), s("x11grab"), s("-framerate"), c.fps.to_string(),
            s("-video_size"), format!("{}x{}", c.width, c.height), s("-draw_mouse"), s("1"),
            s("-i"), format!("{}+0,0", c.display),
        ]);
        a.extend([
            s("-thread_queue_size"), s("1024"), s("-f"), s("pulse"), s("-use_wallclock_as_timestamps"), s("1"),
            s("-fragment_size"), s("1920"), s("-sample_rate"), s("48000"), s("-channels"), s("1"), s("-i"), c.mic.clone(),
        ]);
        if let Some(src) = &c.system {
            a.extend([
                s("-thread_queue_size"), s("1024"), s("-f"), s("pulse"), s("-use_wallclock_as_timestamps"), s("1"),
                s("-fragment_size"), s("1920"), s("-sample_rate"), s("48000"), s("-channels"), s("1"), s("-i"), src.clone(),
            ]);
        }
        a.extend([s("-copyts"), s("-map"), s("0:v"), s("-map"), s("1:a")]);
        if c.system.is_some() {
            a.extend([s("-map"), s("2:a")]);
        }
        a.extend([
            s("-c:v"), s("libx264"), s("-preset"), s("ultrafast"), s("-tune"), s("zerolatency"), s("-crf"), s("23"),
            s("-pix_fmt"), s("yuv420p"), s("-g"), s("60"), s("-c:a"), s("pcm_s16le"),
            f.video.to_string_lossy().into_owned(),
        ]);
        let raw = |input: &str, out: &Path| {
            vec![
                s("-map"), input.to_string(), s("-ac"), s("1"), s("-ar"), s("16000"), s("-f"), s("s16le"),
                s("-flush_packets"), s("1"), out.to_string_lossy().into_owned(),
            ]
        };
        a.extend(raw("1:a", &f.live_mic));
        if let Some(p) = &f.live_system {
            a.extend(raw("2:a", p));
        }
        a
    }
}

impl Capture for FfmpegCapture {
    fn start_segment(&mut self, files: &SegmentFiles) -> Result<()> {
        if self.child.is_some() {
            bail!("a capture segment is already running");
        }
        if let (Some(file), None) = (&self.cfg.fake_mic, &self.fake_mic_player) {
            ensure_fake_mic_sink()?;
            self.fake_mic_player = Some(
                Command::new("paplay")
                    .arg(format!("--device={FAKE_MIC_SINK}"))
                    .arg(file)
                    .stdin(Stdio::null())
                    .stdout(Stdio::null())
                    .stderr(Stdio::null())
                    .spawn()
                    .context("start paplay for AGENTREC_FAKE_MIC")?,
            );
        }
        let log = std::fs::OpenOptions::new().create(true).append(true).open(&self.log)?;
        let child = Command::new("ffmpeg")
            .args(self.args(files))
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(log)
            .spawn()
            .context("start ffmpeg")?;
        self.child = Some(child);
        Ok(())
    }

    fn stop_segment(&mut self) -> Result<()> {
        let Some(mut child) = self.child.take() else { return Ok(()) };
        if let Some(stdin) = child.stdin.as_mut() {
            let _ = stdin.write_all(b"q\n");
            let _ = stdin.flush();
        }
        let deadline = Instant::now() + Duration::from_secs(8);
        loop {
            if let Some(status) = child.try_wait()? {
                if !status.success() && status.code() != Some(255) {
                    bail!("ffmpeg exited with {status}; see {}", self.log.display());
                }
                return Ok(());
            }
            if Instant::now() > deadline {
                let _ = child.kill();
                let _ = child.wait();
                return Ok(());
            }
            std::thread::sleep(Duration::from_millis(50));
        }
    }
}

impl Drop for FfmpegCapture {
    fn drop(&mut self) {
        let _ = self.stop_segment();
        if let Some(mut p) = self.fake_mic_player.take() {
            let _ = p.kill();
            let _ = p.wait();
        }
    }
}

/// Read the last `ms` of a growing 16 kHz s16le raw file.
pub fn tail_raw(path: &Path, ms: u64) -> Vec<f32> {
    use std::io::{Read, Seek, SeekFrom};
    let Ok(mut f) = std::fs::File::open(path) else { return vec![] };
    let len = f.metadata().map(|m| m.len()).unwrap_or(0) & !1;
    let want = (ms * 32).min(len);
    if f.seek(SeekFrom::Start(len - want)).is_err() {
        return vec![];
    }
    let mut buf = vec![0u8; want as usize];
    if f.read_exact(&mut buf).is_err() {
        return vec![];
    }
    buf.chunks_exact(2).map(|c| i16::from_le_bytes([c[0], c[1]]) as f32 / 32768.0).collect()
}
