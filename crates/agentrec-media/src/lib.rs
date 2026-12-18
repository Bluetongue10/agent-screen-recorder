pub mod capture;
pub mod ffmpeg;
pub mod importer;
pub mod live;
pub mod pipeline;
pub mod recorder;
pub mod session;
pub mod sources;
pub mod transcribe;

use std::path::PathBuf;

fn home() -> PathBuf {
    PathBuf::from(std::env::var_os("HOME").unwrap_or_default())
}

/// Per-user app data: the model and settings.
/// macOS: `~/Library/Application Support/agentrec`. Linux: `$XDG_DATA_HOME/agentrec` for
/// data and `$XDG_CONFIG_HOME/agentrec` for settings.
pub fn data_dir() -> PathBuf {
    if cfg!(target_os = "macos") {
        return home().join("Library/Application Support/agentrec");
    }
    std::env::var_os("XDG_DATA_HOME").map(PathBuf::from).unwrap_or_else(|| home().join(".local/share")).join("agentrec")
}

pub fn config_dir() -> PathBuf {
    if cfg!(target_os = "macos") {
        return data_dir();
    }
    std::env::var_os("XDG_CONFIG_HOME").map(PathBuf::from).unwrap_or_else(|| home().join(".config")).join("agentrec")
}
