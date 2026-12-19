use std::path::Path;

use anyhow::Context;

use crate::attach::slug;
use crate::captions::render_vtt;
use crate::model::{Manifest, Transcript};
use crate::readme::render_readme;

const MAX_SLUG: usize = 48;

pub fn bundle_dir_name(local_stamp: &str, title: &str) -> String {
    let mut s = slug(title);
    if s.len() > MAX_SLUG {
        s.truncate(MAX_SLUG);
        while s.ends_with('-') {
            s.pop();
        }
    }
    if s.is_empty() {
        s = "recording".into();
    }
    format!("{local_stamp}_{s}.showtell")
}

fn write_json<T: serde::Serialize>(path: &Path, v: &T) -> anyhow::Result<()> {
    let mut s = serde_json::to_string_pretty(v)?;
    s.push('\n');
    std::fs::write(path, s).with_context(|| format!("writing {}", path.display()))
}

/// Writes transcript, README, captions, then `manifest.json` last by atomic rename.
pub fn write_bundle_files(dir: &Path, m: &Manifest, t: &Transcript) -> anyhow::Result<()> {
    std::fs::create_dir_all(dir).with_context(|| format!("creating {}", dir.display()))?;
    write_json(&dir.join(&m.transcript.file), t)?;
    std::fs::write(dir.join(&m.readme), render_readme(m, t, dir))?;
    std::fs::write(dir.join("captions.vtt"), render_vtt(t))?;
    let tmp = dir.join(".manifest.json.tmp");
    write_json(&tmp, m)?;
    std::fs::rename(&tmp, dir.join("manifest.json")).context("renaming manifest.json into place")?;
    Ok(())
}

pub fn read_bundle(dir: &Path) -> anyhow::Result<(Manifest, Transcript)> {
    let mp = dir.join("manifest.json");
    let m: Manifest = serde_json::from_slice(&std::fs::read(&mp).with_context(|| format!("reading {}", mp.display()))?)
        .with_context(|| format!("parsing {}", mp.display()))?;
    let tp = dir.join(&m.transcript.file);
    let t: Transcript = serde_json::from_slice(&std::fs::read(&tp).with_context(|| format!("reading {}", tp.display()))?)
        .with_context(|| format!("parsing {}", tp.display()))?;
    Ok((m, t))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dir_name() {
        assert_eq!(bundle_dir_name("2026-12-16_2231", "Checkout sync"), "2026-12-16_2231_checkout-sync.showtell");
        assert_eq!(bundle_dir_name("2026-12-16_2231", "  !! "), "2026-12-16_2231_recording.showtell");
    }
}
