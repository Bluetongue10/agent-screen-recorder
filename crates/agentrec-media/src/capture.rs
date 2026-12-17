//! TEMPORARY (first build): capture through an ffmpeg subprocess using x11grab
//! and PulseAudio. Native PipeWire capture replaces this in PLAN.md's M5.

use anyhow::{bail, Context, Result};
use serde::{Deserialize, Serialize};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CaptureConfig {
    pub display: String,
    pub width: u32,
    pub height: u32,
    pub fps: u32,
    /// PulseAudio source for the mic.
    pub mic: String,
    pub mic_label: String,
    /// `AGENTREC_FAKE_MIC`: a file paced in real time into a FIFO that capture
    /// reads with arrival-time stamps, as it reads a pulse source. Needs no
    /// PulseAudio module, which this test desktop refuses to load.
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
            Some(p) => (String::new(), format!("file:{}", p.file_name().unwrap_or_default().to_string_lossy())),
            None => {
                let src = pactl_default("Default Source").unwrap_or_else(|| "default".into());
                (src.clone(), src)
            }
        };
        let system = system_audio.then(|| format!("{}.monitor", pactl_default("Default Sink").unwrap_or_else(|| "@DEFAULT_SINK@".into())));
        Ok(CaptureConfig { display, width, height, fps: 30, mic, mic_label, fake_mic, system })
    }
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
    fake_mic_player: Option<(Child, Instant)>,
    fake_mic_played_ms: u64,
    log: PathBuf,
}

impl FfmpegCapture {
    pub fn new(cfg: CaptureConfig, log: PathBuf) -> Self {
        FfmpegCapture { cfg, child: None, fake_mic_player: None, fake_mic_played_ms: 0, log }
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
        let mic_input = match &c.fake_mic {
            Some(_) => vec![s("-f"), s("s16le"), s("-sample_rate"), s("48000"), s("-ch_layout"), s("mono"), s("-use_wallclock_as_timestamps"), s("1"),
                s("-i"), fake_mic_fifo(f).to_string_lossy().into_owned()],
            None => vec![s("-f"), s("pulse"), s("-use_wallclock_as_timestamps"), s("1"), s("-fragment_size"), s("1920"),
                s("-sample_rate"), s("48000"), s("-channels"), s("1"), s("-i"), c.mic.clone()],
        };
        a.extend([s("-thread_queue_size"), s("1024")]);
        a.extend(mic_input);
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
                s("-map"), input.to_string(), s("-af"), s("asetpts=STARTPTS+N/SR/TB"), s("-ac"), s("1"), s("-ar"), s("16000"), s("-f"), s("s16le"),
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
        if let Some(file) = &self.cfg.fake_mic {
            let fifo = fake_mic_fifo(files);
            let _ = std::fs::remove_file(&fifo);
            let st = Command::new("mkfifo").arg(&fifo).status().context("mkfifo")?;
            anyhow::ensure!(st.success(), "mkfifo {}", fifo.display());
            let player = Command::new("ffmpeg")
                .args(["-hide_banner", "-loglevel", "quiet", "-ss"])
                .arg(format!("{:.3}", self.fake_mic_played_ms as f64 / 1000.0))
                .arg("-i")
                .arg(file)
                .args(["-af", "apad,arealtime", "-f", "s16le", "-ar", "48000", "-ac", "1", "-y"])
                .arg(&fifo)
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .spawn()
                .context("start the AGENTREC_FAKE_MIC player")?;
            self.fake_mic_player = Some((player, Instant::now()));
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
        let result = self.stop_ffmpeg();
        if let Some((mut p, started)) = self.fake_mic_player.take() {
            let _ = p.kill();
            let _ = p.wait();
            self.fake_mic_played_ms += started.elapsed().as_millis() as u64;
        }
        result
    }
}

impl FfmpegCapture {
    fn stop_ffmpeg(&mut self) -> Result<()> {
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
    }
}

fn fake_mic_fifo(files: &SegmentFiles) -> PathBuf {
    files.video.with_extension("fakemic.fifo")
}

/// Read the last `ms` of a growing 16 kHz s16le raw file.
pub fn tail_raw(path: &Path, ms: u64) -> Vec<f32> {
    audio_window(path, ms).map(|(_, samples)| samples).unwrap_or_default()
}

pub(crate) fn audio_window(path: &Path, ms: u64) -> Option<(u64, Vec<f32>)> {
    use std::io::{Read, Seek, SeekFrom};
    let mut f = std::fs::File::open(path).ok()?;
    let len = f.metadata().ok()?.len() & !1;
    let want = (ms * 32).min(len);
    f.seek(SeekFrom::Start(len - want)).ok()?;
    let mut buf = vec![0u8; want as usize];
    f.read_exact(&mut buf).ok()?;
    let samples = buf.chunks_exact(2).map(|c| i16::from_le_bytes([c[0], c[1]]) as f32 / 32768.0).collect();
    Some((len / 32, samples))
}
