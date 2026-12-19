use crate::shortcuts::Shortcuts;
use agentrec_core::Mode;
use agentrec_media::capture::{FfmpegCapture, Resolution, SegmentFiles};
use agentrec_media::live::{LiveHandle, LiveSource};
use agentrec_media::pipeline::Progress;
use agentrec_media::recorder::Phase;
use agentrec_media::session::RecordingSession;
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Settings {
    pub mode: Mode,
    pub system_audio: bool,
    pub live: bool,
    pub overlay_layout: String,
    #[serde(default)]
    pub resolution: Resolution,
    #[serde(default)]
    pub shortcuts: Shortcuts,
}

impl Default for Settings {
    fn default() -> Self {
        Settings { mode: Mode::Walkthrough, system_audio: false, live: false, overlay_layout: "side".into(), resolution: Resolution::default(), shortcuts: Shortcuts::default() }
    }
}

fn settings_path() -> PathBuf {
    agentrec_media::config_dir().join("settings.json")
}

impl Settings {
    pub fn load() -> Self {
        Self::load_from(&settings_path())
    }
    pub fn save(&self) {
        self.save_to(&settings_path());
    }
    fn load_from(path: &Path) -> Self {
        std::fs::read(path).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default()
    }
    fn save_to(&self, path: &Path) {
        let _ = std::fs::create_dir_all(path.parent().unwrap());
        let _ = std::fs::write(path, serde_json::to_vec_pretty(self).unwrap());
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

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn shortcuts_survive_a_restart_and_old_files_get_the_defaults() {
        let dir = std::env::temp_dir().join(format!("agentrec-settings-{}", std::process::id()));
        let path = dir.join("settings.json");
        assert_eq!(Settings::load_from(&path), Settings::default());

        let mut chosen = Settings { live: true, ..Default::default() };
        chosen.shortcuts = serde_json::from_value(json!({ "draw": "Ctrl+Alt+K", "panel": "F9" })).unwrap();
        chosen.save_to(&path);
        assert_eq!(Settings::load_from(&path), chosen);

        // As written before shortcuts could be changed.
        let old = json!({ "mode": "meeting", "system_audio": true, "live": true, "overlay_layout": "caption", "resolution": "720p" });
        std::fs::write(&path, old.to_string()).unwrap();
        let loaded = Settings::load_from(&path);
        assert_eq!((loaded.mode, loaded.overlay_layout.as_str()), (Mode::Meeting, "caption"));
        assert_eq!(loaded.shortcuts, Shortcuts::default());
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
