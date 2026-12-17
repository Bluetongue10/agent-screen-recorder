use agentrec_core::Mode;
use agentrec_media::capture::{FfmpegCapture, SegmentFiles};
use agentrec_media::live::{LiveHandle, LiveSource};
use agentrec_media::pipeline::Progress;
use agentrec_media::recorder::Phase;
use agentrec_media::session::RecordingSession;
use serde::{Deserialize, Serialize};
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Settings {
    pub mode: Mode,
    pub system_audio: bool,
    pub live: bool,
    pub overlay_layout: String,
}

impl Default for Settings {
    fn default() -> Self {
        Settings { mode: Mode::Walkthrough, system_audio: false, live: false, overlay_layout: "side".into() }
    }
}

fn settings_path() -> PathBuf {
    let base = std::env::var_os("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(std::env::var_os("HOME").unwrap_or_default()).join(".config"));
    base.join("agentrec/settings.json")
}

impl Settings {
    pub fn load() -> Self {
        std::fs::read(settings_path()).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default()
    }
    pub fn save(&self) {
        let p = settings_path();
        let _ = std::fs::create_dir_all(p.parent().unwrap());
        let _ = std::fs::write(p, serde_json::to_vec_pretty(self).unwrap());
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct Levels {
    pub mic: f32,
    pub system: f32,
}

#[derive(Debug, Clone, Serialize)]
pub struct ErrorInfo {
    pub step: String,
    pub message: String,
}

/// What every window renders.
#[derive(Debug, Clone, Serialize)]
pub struct AppState {
    pub system_audio: bool,
    pub can_reprocess: bool,
    pub transcriber_ready: bool,
    pub phase: Phase,
    pub mode: Mode,
    pub countdown: u32,
    pub elapsed_ms: u64,
    pub levels: Levels,
    pub no_call_audio: bool,
    pub overlay_visible: bool,
    pub processing: Option<Progress>,
    pub review_path: Option<String>,
    pub error: Option<ErrorInfo>,
}

pub enum UndoStep {
    Commit(String),
    Clear(Vec<String>),
}

pub struct Recording {
    pub session: RecordingSession,
    pub capture: FfmpegCapture,
    pub current: Option<(SegmentFiles, u64)>,
    pub done_ms: u64,
    pub undo: Vec<UndoStep>,
    pub live: Option<LiveHandle>,
    pub live_src: Arc<Mutex<LiveSource>>,
    pub last_call_sound_us: u64,
    pub freeze_count: u32,
}

impl Recording {
    pub fn elapsed_ms(&self) -> u64 {
        self.done_ms + self.current.as_ref().map(|(_, spawn)| (agentrec_media::capture::wall_us().saturating_sub(*spawn)) / 1000).unwrap_or(0)
    }
}

pub struct Core {
    pub phase: Phase,
    pub settings: Settings,
    pub countdown: u32,
    pub countdown_gen: u64,
    pub rec: Option<Recording>,
    pub levels: Levels,
    pub no_call_audio: bool,
    pub overlay_visible: bool,
    pub processing: Option<Progress>,
    pub review_path: Option<PathBuf>,
    pub error: Option<ErrorInfo>,
    pub last_session_dir: Option<PathBuf>,
}

impl Core {
    pub fn new() -> Self {
        Core {
            phase: Phase::Idle,
            settings: Settings::load(),
            countdown: 0,
            countdown_gen: 0,
            rec: None,
            levels: Levels { mic: 0.0, system: 0.0 },
            no_call_audio: false,
            overlay_visible: true,
            processing: None,
            review_path: None,
            error: None,
            last_session_dir: None,
        }
    }

    pub fn snapshot(&self) -> AppState {
        AppState {
            system_audio: self.settings.system_audio,
            can_reprocess: self.last_session_dir.is_some(),
            transcriber_ready: crate::actions::engine_ready(),
            phase: self.phase,
            mode: self.rec.as_ref().map(|r| r.session.mode).unwrap_or(self.settings.mode),
            countdown: self.countdown,
            elapsed_ms: self.rec.as_ref().map(|r| r.elapsed_ms()).unwrap_or(0),
            levels: self.levels.clone(),
            no_call_audio: self.no_call_audio,
            overlay_visible: self.overlay_visible,
            processing: self.processing.clone(),
            review_path: self.review_path.as_ref().map(|p| p.to_string_lossy().into_owned()),
            error: self.error.clone(),
        }
    }
}
