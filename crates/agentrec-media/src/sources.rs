//! Automatic discovery of available monitors and application windows on macOS
//! (ScreenCaptureKit via `agentrec-sck`) and Linux (X11 via `xrandr`, `xprop`,
//! and `xwininfo`), plus selection resolution and fallback.

use crate::capture::{display_size, sck};
use agentrec_core::SourceKind;
use anyhow::{bail, Context, Result};
use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use std::process::Command;

pub const MIN_WINDOW_WIDTH: u32 = 120;
pub const MIN_WINDOW_HEIGHT: u32 = 80;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DisplaySource {
    pub id: String,
    pub name: String,
    pub main: bool,
    pub x: i32,
    pub y: i32,
    /// Size in logical window coordinates (macOS points, Linux X11 pixels).
    pub width: u32,
    pub height: u32,
    /// Size in physical pixels (macOS backing pixels, Linux X11 pixels).
    pub pixel_width: u32,
    pub pixel_height: u32,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WindowSource {
    pub id: String,
    pub app: String,
    pub title: String,
    pub x: i32,
    pub y: i32,
    /// Size in logical window coordinates (macOS points, Linux X11 pixels).
    pub width: u32,
    pub height: u32,
    /// Size in physical capture pixels (macOS backing pixels, Linux X11 pixels).
    pub pixel_width: u32,
    pub pixel_height: u32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pid: Option<u32>,
}

impl WindowSource {
    pub fn label(&self) -> String {
        let app = self.app.trim();
        let title = self.title.trim();
        if app.is_empty() {
            title.to_string()
        } else if title.is_empty() || title.eq_ignore_ascii_case(app) {
            app.to_string()
        } else {
            format!("{app} — {title}")
        }
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct DiscoveredSources {
    pub displays: Vec<DisplaySource>,
    pub windows: Vec<WindowSource>,
}

impl DiscoveredSources {
    pub fn main_display(&self) -> Option<&DisplaySource> {
        self.displays.iter().find(|d| d.main).or(self.displays.first())
    }

    pub fn find_display(&self, id: &str) -> Option<&DisplaySource> {
        self.displays
            .iter()
            .find(|d| d.id == id)
            .or_else(|| self.displays.iter().find(|d| d.name.eq_ignore_ascii_case(id)))
    }

    pub fn find_window(&self, id: &str) -> Option<&WindowSource> {
        if let Some(w) = self.windows.iter().find(|w| w.id == id) {
            return Some(w);
        }
        let target_num = normalize_window_id(id)?;
        self.windows.iter().find(|w| normalize_window_id(&w.id) == Some(target_num))
    }
}

/// Persisted user selection in settings (or CLI request).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum SourceSelection {
    Display {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        id: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        name: Option<String>,
    },
    Window {
        id: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        app: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        title: Option<String>,
    },
}

impl Default for SourceSelection {
    fn default() -> Self {
        SourceSelection::Display { id: None, name: None }
    }
}

impl SourceSelection {
    pub fn main_display() -> Self {
        Self::default()
    }

    pub fn display(id: impl Into<String>, name: Option<String>) -> Self {
        SourceSelection::Display { id: Some(id.into()), name }
    }

    pub fn window(id: impl Into<String>, app: Option<String>, title: Option<String>) -> Self {
        SourceSelection::Window { id: id.into(), app, title }
    }

    pub fn kind(&self) -> SourceKind {
        match self {
            SourceSelection::Display { .. } => SourceKind::Display,
            SourceSelection::Window { .. } => SourceKind::Window,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ResolvedTarget {
    Display(DisplaySource),
    Window(WindowSource),
}

impl ResolvedTarget {
    pub fn kind(&self) -> SourceKind {
        match self {
            ResolvedTarget::Display(_) => SourceKind::Display,
            ResolvedTarget::Window(_) => SourceKind::Window,
        }
    }

    pub fn id(&self) -> &str {
        match self {
            ResolvedTarget::Display(d) => &d.id,
            ResolvedTarget::Window(w) => &w.id,
        }
    }

    pub fn name(&self) -> String {
        match self {
            ResolvedTarget::Display(d) => d.name.clone(),
            ResolvedTarget::Window(w) => w.label(),
        }
    }

    pub fn pixel_size(&self) -> (u32, u32) {
        match self {
            ResolvedTarget::Display(d) => (d.pixel_width, d.pixel_height),
            ResolvedTarget::Window(w) => (w.pixel_width, w.pixel_height),
        }
    }

    pub fn logical_bounds(&self) -> [i32; 4] {
        match self {
            ResolvedTarget::Display(d) => [d.x, d.y, d.width as i32, d.height as i32],
            ResolvedTarget::Window(w) => [w.x, w.y, w.width as i32, w.height as i32],
        }
    }

    pub fn app(&self) -> Option<&str> {
        match self {
            ResolvedTarget::Display(_) => None,
            ResolvedTarget::Window(w) => (!w.app.is_empty()).then_some(w.app.as_str()),
        }
    }

    pub fn title(&self) -> Option<&str> {
        match self {
            ResolvedTarget::Display(_) => None,
            ResolvedTarget::Window(w) => (!w.title.is_empty()).then_some(w.title.as_str()),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SourceResolution {
    pub target: ResolvedTarget,
    /// Set when the requested display or window disappeared and we fell back to the main display.
    pub fallback_reason: Option<String>,
}

/// Resolve a saved selection against currently discovered sources, falling back
/// to the main display if the saved display or window is gone.
pub fn resolve_source(sources: &DiscoveredSources, selection: &SourceSelection, env_display: Option<&str>) -> Result<SourceResolution> {
    let main = sources.main_display().context("no display found")?;
    match selection {
        SourceSelection::Display { id: None, .. } => {
            if let Some(env_id) = env_display.map(str::trim).filter(|s| !s.is_empty()) {
                if let Some(d) = sources.find_display(env_id) {
                    return Ok(SourceResolution { target: ResolvedTarget::Display(d.clone()), fallback_reason: None });
                }
                return Ok(SourceResolution {
                    target: ResolvedTarget::Display(main.clone()),
                    fallback_reason: Some(format!("Display \"{env_id}\" is unavailable; recording {} instead.", main.name)),
                });
            }
            Ok(SourceResolution { target: ResolvedTarget::Display(main.clone()), fallback_reason: None })
        }
        SourceSelection::Display { id: Some(id), name } => {
            if let Some(d) = sources.find_display(id) {
                return Ok(SourceResolution { target: ResolvedTarget::Display(d.clone()), fallback_reason: None });
            }
            let label = name.as_deref().filter(|s| !s.is_empty()).unwrap_or(id);
            Ok(SourceResolution {
                target: ResolvedTarget::Display(main.clone()),
                fallback_reason: Some(format!("Display \"{label}\" is no longer connected; recording {} instead.", main.name)),
            })
        }
        SourceSelection::Window { id, app, title } => {
            if let Some(w) = sources.find_window(id) {
                return Ok(SourceResolution { target: ResolvedTarget::Window(w.clone()), fallback_reason: None });
            }
            let label = format_saved_window(id, app.as_deref(), title.as_deref());
            Ok(SourceResolution {
                target: ResolvedTarget::Display(main.clone()),
                fallback_reason: Some(format!("Window \"{label}\" is no longer open; recording {} instead.", main.name)),
            })
        }
    }
}

/// Resolve an explicit CLI request without silent fallback.
pub fn resolve_strict(sources: &DiscoveredSources, selection: &SourceSelection) -> Result<ResolvedTarget> {
    match selection {
        SourceSelection::Display { id: None, .. } => {
            let env = std::env::var("AGENTREC_DISPLAY").ok();
            Ok(resolve_source(sources, selection, env.as_deref())?.target)
        }
        SourceSelection::Display { id: Some(id), .. } => sources
            .find_display(id)
            .cloned()
            .map(ResolvedTarget::Display)
            .with_context(|| format!("display \"{id}\" not found; run `agentrec sources` to list available displays")),
        SourceSelection::Window { id, .. } => sources
            .find_window(id)
            .cloned()
            .map(ResolvedTarget::Window)
            .with_context(|| format!("window \"{id}\" not found; run `agentrec sources` to list available windows")),
    }
}

fn format_saved_window(id: &str, app: Option<&str>, title: Option<&str>) -> String {
    match (app.map(str::trim).filter(|s| !s.is_empty()), title.map(str::trim).filter(|s| !s.is_empty())) {
        (Some(a), Some(t)) if !a.eq_ignore_ascii_case(t) => format!("{a} — {t}"),
        (_, Some(t)) => t.to_string(),
        (Some(a), None) => a.to_string(),
        (None, None) => id.to_string(),
    }
}

pub fn normalize_window_id(id: &str) -> Option<u64> {
    let s = id.trim();
    if let Some(hex) = s.strip_prefix("0x").or_else(|| s.strip_prefix("0X")) {
        u64::from_str_radix(hex, 16).ok()
    } else {
        s.parse::<u64>().ok()
    }
}

/// Discover all connected displays and open application windows on the current OS.
pub fn discover() -> Result<DiscoveredSources> {
    #[cfg(target_os = "macos")]
    {
        let info = sck::info()?;
        Ok(sources_from_sck_info(&info, Some(std::process::id())))
    }
    #[cfg(not(target_os = "macos"))]
    {
        let display = std::env::var("DISPLAY").unwrap_or_else(|_| ":0".into());
        Ok(discover_x11(&display, Some(std::process::id())))
    }
}

/// Query current logical bounds `[x, y, width, height]` of a window, in case it
/// was moved or resized after recording started.
pub fn window_bounds(window_id: &str) -> Option<[i32; 4]> {
    #[cfg(target_os = "macos")]
    {
        let sources = discover().ok()?;
        sources.find_window(window_id).map(|w| [w.x, w.y, w.width as i32, w.height as i32])
    }
    #[cfg(not(target_os = "macos"))]
    {
        let display = std::env::var("DISPLAY").unwrap_or_else(|_| ":0".into());
        let out = Command::new("xwininfo").args(["-display", &display, "-id", window_id]).output().ok()?;
        if !out.status.success() {
            return None;
        }
        let geom = parse_xwininfo(&String::from_utf8_lossy(&out.stdout))?;
        Some([geom.x, geom.y, geom.width as i32, geom.height as i32])
    }
}

// ------------------------------------------------------------ ScreenCaptureKit

fn is_agentrec_name(name: &str) -> bool {
    let low = name.trim().to_ascii_lowercase();
    low == "agentrec" || low == "agentrec-app" || low.starts_with("agentrec ") || low.starts_with("agentrec ·")
}

/// Convert `agentrec-sck info` output into `DiscoveredSources`, applying defensive
/// filtering for own windows, tiny windows, and desktop/panel windows.
pub fn sources_from_sck_info(info: &sck::Info, exclude_pid: Option<u32>) -> DiscoveredSources {
    let displays = info
        .displays
        .iter()
        .map(|d| DisplaySource {
            id: d.id.to_string(),
            name: d.name.clone(),
            main: d.main,
            x: d.x,
            y: d.y,
            width: d.width,
            height: d.height,
            pixel_width: d.pixel_width,
            pixel_height: d.pixel_height,
        })
        .collect();

    let windows = info
        .windows
        .iter()
        .filter(|w| {
            if w.width < MIN_WINDOW_WIDTH || w.height < MIN_WINDOW_HEIGHT {
                return false;
            }
            if exclude_pid.is_some() && w.pid == exclude_pid {
                return false;
            }
            if is_agentrec_name(&w.app) || is_agentrec_name(&w.title) {
                return false;
            }
            let title = w.title.trim();
            if title.is_empty() {
                return false;
            }
            true
        })
        .map(|w| WindowSource {
            id: w.id.to_string(),
            app: w.app.trim().to_string(),
            title: w.title.trim().to_string(),
            x: w.x,
            y: w.y,
            width: w.width,
            height: w.height,
            pixel_width: w.pixel_width.max(1),
            pixel_height: w.pixel_height.max(1),
            pid: w.pid,
        })
        .collect();

    DiscoveredSources { displays, windows }
}

// ------------------------------------------------------------------- Linux X11

pub fn discover_x11(display: &str, exclude_pid: Option<u32>) -> DiscoveredSources {
    let mut displays = Command::new("xrandr")
        .args(["--display", display, "--listmonitors"])
        .output()
        .ok()
        .filter(|o| o.status.success())
        .map(|o| parse_xrandr_monitors(&String::from_utf8_lossy(&o.stdout)))
        .unwrap_or_default();

    if displays.is_empty() {
        let (w, h) = display_size(display).unwrap_or((1920, 1080));
        displays.push(DisplaySource {
            id: display.to_string(),
            name: format!("Display {display}"),
            main: true,
            x: 0,
            y: 0,
            width: w,
            height: h,
            pixel_width: w,
            pixel_height: h,
        });
    }

    let window_ids = x11_client_window_ids(display);
    let mut windows = Vec::new();
    for wid in window_ids {
        let Ok(xp) = Command::new("xprop")
            .args(["-display", display, "-id", &wid, "_NET_WM_NAME", "WM_NAME", "WM_CLASS", "_NET_WM_WINDOW_TYPE", "_NET_WM_STATE", "_NET_WM_PID"])
            .output()
        else {
            continue;
        };
        if !xp.status.success() {
            continue;
        }
        let Ok(xi) = Command::new("xwininfo").args(["-display", display, "-id", &wid]).output() else {
            continue;
        };
        if !xi.status.success() {
            continue;
        }
        if let Some(win) = parse_x11_window(&wid, &String::from_utf8_lossy(&xp.stdout), &String::from_utf8_lossy(&xi.stdout), exclude_pid) {
            windows.push(win);
        }
    }

    DiscoveredSources { displays, windows }
}

fn x11_client_window_ids(display: &str) -> Vec<String> {
    if let Ok(out) = Command::new("xprop").args(["-display", display, "-root", "_NET_CLIENT_LIST_STACKING"]).output() {
        if out.status.success() {
            let mut ids = parse_xprop_window_list(&String::from_utf8_lossy(&out.stdout));
            if !ids.is_empty() {
                // Stacking order is bottom-to-top; reverse so top-most/recent windows appear first.
                ids.reverse();
                return ids;
            }
        }
    }
    if let Ok(out) = Command::new("xprop").args(["-display", display, "-root", "_NET_CLIENT_LIST"]).output() {
        if out.status.success() {
            let ids = parse_xprop_window_list(&String::from_utf8_lossy(&out.stdout));
            if !ids.is_empty() {
                return ids;
            }
        }
    }
    vec![]
}

/// Parse `xrandr --listmonitors` output.
/// Example line: ` 0: +*HDMI-1 3840/597x2160/336+0+0  HDMI-1`
pub fn parse_xrandr_monitors(output: &str) -> Vec<DisplaySource> {
    let mut out = Vec::new();
    for line in output.lines() {
        let trimmed = line.trim();
        let Some((idx_part, rest)) = trimmed.split_once(':') else { continue };
        if idx_part.trim().parse::<usize>().is_err() {
            continue;
        }
        let mut tokens = rest.split_whitespace();
        let Some(name_tok) = tokens.next() else { continue };
        let Some(geom_tok) = tokens.next() else { continue };
        let main = name_tok.contains('*');
        let name = name_tok.trim_start_matches(['+', '*']).to_string();
        if name.is_empty() {
            continue;
        }
        let Some((width, height, x, y)) = parse_xrandr_geom(geom_tok) else { continue };
        if width == 0 || height == 0 {
            continue;
        }
        out.push(DisplaySource {
            id: name.clone(),
            name,
            main,
            x,
            y,
            width,
            height,
            pixel_width: width,
            pixel_height: height,
        });
    }
    if !out.is_empty() && !out.iter().any(|d| d.main) {
        out[0].main = true;
    }
    out
}

/// Parse `<w>/<wmm>x<h>/<hmm>+<x>+<y>` (also handles signed offsets like `+-1920+0` or `-1920+0`).
fn parse_xrandr_geom(tok: &str) -> Option<(u32, u32, i32, i32)> {
    let (w_part, rest) = tok.split_once('x')?;
    let w: u32 = w_part.split('/').next()?.parse().ok()?;
    let h_end = rest.find(['+', '-'])?;
    let h_part = &rest[..h_end];
    let h: u32 = h_part.split('/').next()?.parse().ok()?;
    let offsets = &rest[h_end..];
    let (x, y) = parse_signed_pair(offsets)?;
    Some((w, h, x, y))
}

fn parse_signed_pair(s: &str) -> Option<(i32, i32)> {
    let bytes = s.as_bytes();
    let parse_one = |mut i: usize| -> Option<(i32, usize)> {
        let mut neg = false;
        while i < bytes.len() && (bytes[i] == b'+' || bytes[i] == b'-') {
            if bytes[i] == b'-' {
                neg = !neg;
            }
            i += 1;
        }
        let start = i;
        while i < bytes.len() && bytes[i].is_ascii_digit() {
            i += 1;
        }
        if i == start {
            return None;
        }
        let val: i32 = s[start..i].parse().ok()?;
        Some((if neg { -val } else { val }, i))
    };
    let (x, next) = parse_one(0)?;
    let (y, _) = parse_one(next)?;
    Some((x, y))
}

/// Parse `xprop -root _NET_CLIENT_LIST` or `_NET_CLIENT_LIST_STACKING`.
pub fn parse_xprop_window_list(output: &str) -> Vec<String> {
    let Some((_, rhs)) = output.split_once('#') else { return vec![] };
    let mut seen = HashSet::new();
    let mut ids = Vec::new();
    for tok in rhs.split([',', ' ', '\t', '\n', '\r']) {
        let tok = tok.trim();
        if tok.starts_with("0x") && tok.len() > 2 && seen.insert(tok.to_string()) {
            ids.push(tok.to_string());
        }
    }
    ids
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct XWinGeom {
    pub x: i32,
    pub y: i32,
    pub width: u32,
    pub height: u32,
    pub viewable: bool,
    pub input_output: bool,
}

pub(crate) fn parse_xwininfo(output: &str) -> Option<XWinGeom> {
    let mut x = None;
    let mut y = None;
    let mut width = None;
    let mut height = None;
    let mut viewable = false;
    let mut input_output = true;

    for line in output.lines() {
        let l = line.trim();
        if let Some(v) = l.strip_prefix("Absolute upper-left X:") {
            x = v.trim().parse().ok();
        } else if let Some(v) = l.strip_prefix("Absolute upper-left Y:") {
            y = v.trim().parse().ok();
        } else if let Some(v) = l.strip_prefix("Width:") {
            width = v.trim().parse().ok();
        } else if let Some(v) = l.strip_prefix("Height:") {
            height = v.trim().parse().ok();
        } else if let Some(v) = l.strip_prefix("Map State:") {
            viewable = v.trim() == "IsViewable";
        } else if let Some(v) = l.strip_prefix("Class:") {
            input_output = v.trim() == "InputOutput";
        }
    }
    Some(XWinGeom { x: x?, y: y?, width: width?, height: height?, viewable, input_output })
}

const EXCLUDED_X11_WINDOW_TYPES: &[&str] = &[
    "_NET_WM_WINDOW_TYPE_DESKTOP",
    "_NET_WM_WINDOW_TYPE_DOCK",
    "_NET_WM_WINDOW_TYPE_TOOLBAR",
    "_NET_WM_WINDOW_TYPE_MENU",
    "_NET_WM_WINDOW_TYPE_SPLASH",
    "_NET_WM_WINDOW_TYPE_NOTIFICATION",
    "_NET_WM_WINDOW_TYPE_TOOLTIP",
    "_NET_WM_WINDOW_TYPE_DROPDOWN_MENU",
    "_NET_WM_WINDOW_TYPE_POPUP_MENU",
    "_NET_WM_WINDOW_TYPE_COMBO",
    "_NET_WM_WINDOW_TYPE_DND",
];

const EXCLUDED_X11_WINDOW_STATES: &[&str] = &[
    "_NET_WM_STATE_HIDDEN",
    "_NET_WM_STATE_SKIP_TASKBAR",
];

/// Parse `xprop` and `xwininfo` outputs for one X11 window, filtering out
/// agentrec's own windows, hidden/tiny windows, and desktop/panel windows.
pub fn parse_x11_window(id: &str, xprop_out: &str, xwininfo_out: &str, exclude_pid: Option<u32>) -> Option<WindowSource> {
    let geom = parse_xwininfo(xwininfo_out)?;
    if !geom.viewable || !geom.input_output {
        return None;
    }
    if geom.width < MIN_WINDOW_WIDTH || geom.height < MIN_WINDOW_HEIGHT {
        return None;
    }

    let mut net_name: Option<String> = None;
    let mut wm_name: Option<String> = None;
    let mut wm_class: Vec<String> = Vec::new();
    let mut pid: Option<u32> = None;

    for line in xprop_out.lines() {
        let l = line.trim();
        if let Some((_, rhs)) = l.split_once('=') {
            let lhs = l.split('(').next().unwrap_or("").trim();
            match lhs {
                "_NET_WM_NAME" => {
                    net_name = parse_xprop_quoted_strings(rhs).into_iter().next();
                }
                "WM_NAME" => {
                    wm_name = parse_xprop_quoted_strings(rhs).into_iter().next();
                }
                "WM_CLASS" => {
                    wm_class = parse_xprop_quoted_strings(rhs);
                }
                "_NET_WM_WINDOW_TYPE" => {
                    if EXCLUDED_X11_WINDOW_TYPES.iter().any(|t| rhs.contains(t)) {
                        return None;
                    }
                }
                "_NET_WM_STATE" => {
                    if EXCLUDED_X11_WINDOW_STATES.iter().any(|s| rhs.contains(s)) {
                        return None;
                    }
                }
                "_NET_WM_PID" => {
                    pid = rhs.trim().parse().ok();
                }
                _ => {}
            }
        }
    }

    if exclude_pid.is_some() && pid == exclude_pid {
        return None;
    }

    let title = net_name.or(wm_name).unwrap_or_default().trim().to_string();
    if title.is_empty() {
        return None;
    }

    let app = wm_class
        .get(1)
        .filter(|s| !s.trim().is_empty())
        .or_else(|| wm_class.first())
        .map(|s| s.trim().to_string())
        .unwrap_or_default();

    if is_agentrec_name(&title) || wm_class.iter().any(|c| is_agentrec_name(c)) {
        return None;
    }

    Some(WindowSource {
        id: id.to_string(),
        app,
        title,
        x: geom.x,
        y: geom.y,
        width: geom.width,
        height: geom.height,
        pixel_width: geom.width,
        pixel_height: geom.height,
        pid,
    })
}

/// Extract quoted strings from an xprop value, e.g. `"brave-browser", "Brave-browser"`.
fn parse_xprop_quoted_strings(rhs: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut chars = rhs.chars().peekable();
    while let Some(c) = chars.next() {
        if c != '"' {
            continue;
        }
        let mut buf = String::new();
        while let Some(ch) = chars.next() {
            if ch == '\\' {
                if let Some(esc) = chars.next() {
                    match esc {
                        'n' => buf.push('\n'),
                        't' => buf.push('\t'),
                        '\\' => buf.push('\\'),
                        '"' => buf.push('"'),
                        other => buf.push(other),
                    }
                }
            } else if ch == '"' {
                break;
            } else {
                buf.push(ch);
            }
        }
        out.push(buf);
    }
    out
}

/// Ensure a platform-specific check passes on strict validation.
pub fn validate_selection_non_empty(selection: &SourceSelection) -> Result<()> {
    if let SourceSelection::Window { id, .. } = selection {
        if id.trim().is_empty() {
            bail!("window ID cannot be empty");
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_single_and_multi_monitor_xrandr_output() {
        let single = "Monitors: 1\n 0: +*HDMI-1 3840/597x2160/336+0+0  HDMI-1\n";
        let ds = parse_xrandr_monitors(single);
        assert_eq!(ds.len(), 1);
        assert_eq!(ds[0].id, "HDMI-1");
        assert_eq!(ds[0].name, "HDMI-1");
        assert!(ds[0].main);
        assert_eq!((ds[0].x, ds[0].y, ds[0].width, ds[0].height), (0, 0, 3840, 2160));
        assert_eq!((ds[0].pixel_width, ds[0].pixel_height), (3840, 2160));

        let multi = "\
Monitors: 3
 0: +*eDP-1 1920/309x1080/174+0+0  eDP-1
 1: +DP-1 2560/597x1440/336+1920+0  DP-1
 2: DP-2 1080/300x1920/530+-1080+120  DP-2
";
        let ds = parse_xrandr_monitors(multi);
        assert_eq!(ds.len(), 3);
        assert!(ds[0].main && !ds[1].main && !ds[2].main);
        assert_eq!((ds[1].id.as_str(), ds[1].x, ds[1].y, ds[1].width, ds[1].height), ("DP-1", 1920, 0, 2560, 1440));
        assert_eq!((ds[2].id.as_str(), ds[2].x, ds[2].y, ds[2].width, ds[2].height), ("DP-2", -1080, 120, 1080, 1920));
    }

    #[test]
    fn xrandr_without_primary_star_marks_first_monitor_main() {
        let out = "Monitors: 2\n 0: +HDMI-1 1920/500x1080/280+0+0  HDMI-1\n 1: +DP-1 1280/300x720/200+1920+0  DP-1\n";
        let ds = parse_xrandr_monitors(out);
        assert_eq!(ds.len(), 2);
        assert!(ds[0].main);
        assert!(!ds[1].main);
    }

    #[test]
    fn parses_xprop_window_list_and_dedupes() {
        let s = "_NET_CLIENT_LIST_STACKING(WINDOW): window id # 0x2800004, 0x1a00004, 0x2a00003, 0x2800004\n";
        assert_eq!(parse_xprop_window_list(s), vec!["0x2800004", "0x1a00004", "0x2a00003"]);
        assert!(parse_xprop_window_list("_NET_CLIENT_LIST:  not found.\n").is_empty());
    }

    #[test]
    fn parses_x11_window_and_filters_hidden_desktop_tiny_and_own_windows() {
        let geom_ok = "\
  Absolute upper-left X:  66
  Absolute upper-left Y:  32
  Width: 1600
  Height: 900
  Visual Class: TrueColor
  Class: InputOutput
  Map State: IsViewable
";
        let xprop_ok = r#"
_NET_WM_NAME(UTF8_STRING) = "Checkout \"staging\" - Brave"
WM_NAME(UTF8_STRING) = "Checkout"
WM_CLASS(STRING) = "brave-browser", "Brave-browser"
_NET_WM_WINDOW_TYPE(ATOM) = _NET_WM_WINDOW_TYPE_NORMAL
_NET_WM_STATE(ATOM) = _NET_WM_STATE_MAXIMIZED_HORZ, _NET_WM_STATE_FOCUSED
_NET_WM_PID(CARDINAL) = 638616
"#;
        let w = parse_x11_window("0x2a00003", xprop_ok, geom_ok, Some(9999)).unwrap();
        assert_eq!(w.id, "0x2a00003");
        assert_eq!(w.app, "Brave-browser");
        assert_eq!(w.title, "Checkout \"staging\" - Brave");
        assert_eq!((w.x, w.y, w.width, w.height), (66, 32, 1600, 900));
        assert_eq!(w.pid, Some(638616));

        // Own PID excluded
        assert!(parse_x11_window("0x2a00003", xprop_ok, geom_ok, Some(638616)).is_none());

        // Desktop window excluded
        let desktop = r#"
_NET_WM_NAME(UTF8_STRING) = "Desktop Icons 1"
WM_CLASS(STRING) = "gjs", "Gjs"
_NET_WM_WINDOW_TYPE(ATOM) = _NET_WM_WINDOW_TYPE_DESKTOP
_NET_WM_STATE(ATOM) = _NET_WM_STATE_STICKY
_NET_WM_PID(CARDINAL) = 100
"#;
        assert!(parse_x11_window("0x4400007", desktop, geom_ok, None).is_none());

        // Hidden window excluded
        let hidden = r#"
_NET_WM_NAME(UTF8_STRING) = "Software Updater"
WM_CLASS(STRING) = "update-manager", "Update-manager"
_NET_WM_WINDOW_TYPE(ATOM) = _NET_WM_WINDOW_TYPE_NORMAL
_NET_WM_STATE(ATOM) = _NET_WM_STATE_HIDDEN
_NET_WM_PID(CARDINAL) = 101
"#;
        assert!(parse_x11_window("0x2600007", hidden, geom_ok, None).is_none());

        // Agentrec's own window excluded by class/title even if PID is unknown
        let own = r#"
_NET_WM_NAME(UTF8_STRING) = "agentrec"
WM_CLASS(STRING) = "agentrec-app", "Agentrec-app"
_NET_WM_WINDOW_TYPE(ATOM) = _NET_WM_WINDOW_TYPE_NORMAL
"#;
        assert!(parse_x11_window("0x555", own, geom_ok, None).is_none());

        // Tiny window excluded
        let geom_tiny = "\
  Absolute upper-left X:  0
  Absolute upper-left Y:  0
  Width: 80
  Height: 40
  Class: InputOutput
  Map State: IsViewable
";
        assert!(parse_x11_window("0x2a00003", xprop_ok, geom_tiny, None).is_none());

        // Unmapped window excluded
        let geom_unmapped = geom_ok.replace("IsViewable", "IsUnMapped");
        assert!(parse_x11_window("0x2a00003", xprop_ok, &geom_unmapped, None).is_none());
    }

    #[test]
    fn converts_sck_info_and_filters_agentrec_and_tiny_windows() {
        let raw = r#"{
            "screen": true,
            "mic": "granted",
            "mic_name": "MacBook Pro Microphone",
            "displays": [
                {"id": 1, "main": true, "name": "Built-in Retina Display", "x": 0, "y": 0, "width": 1440, "height": 900, "pixel_width": 2880, "pixel_height": 1800},
                {"id": 2, "main": false, "name": "Studio Display", "x": 1440, "y": 0, "width": 2560, "height": 1440, "pixel_width": 5120, "pixel_height": 2880}
            ],
            "windows": [
                {"id": 101, "app": "Safari", "title": "Checkout", "pid": 500, "x": 100, "y": 80, "width": 1200, "height": 800, "pixel_width": 2400, "pixel_height": 1600},
                {"id": 102, "app": "agentrec", "title": "agentrec", "pid": 777, "x": 0, "y": 0, "width": 1280, "height": 800, "pixel_width": 2560, "pixel_height": 1600},
                {"id": 103, "app": "Helper", "title": "Tiny", "pid": 501, "x": 0, "y": 0, "width": 50, "height": 50, "pixel_width": 100, "pixel_height": 100},
                {"id": 104, "app": "Finder", "title": "   ", "pid": 502, "x": 0, "y": 0, "width": 800, "height": 600, "pixel_width": 1600, "pixel_height": 1200}
            ]
        }"#;
        let info: sck::Info = serde_json::from_str(raw).unwrap();
        let src = sources_from_sck_info(&info, Some(777));
        assert_eq!(src.displays.len(), 2);
        assert_eq!(src.displays[1].name, "Studio Display");
        assert_eq!(src.displays[1].x, 1440);
        assert_eq!(src.windows.len(), 1);
        assert_eq!(src.windows[0].id, "101");
        assert_eq!(src.windows[0].label(), "Safari — Checkout");
        assert_eq!((src.windows[0].pixel_width, src.windows[0].pixel_height), (2400, 1600));
    }

    #[test]
    fn resolves_selection_and_falls_back_to_main_display_when_gone() {
        let sources = DiscoveredSources {
            displays: vec![
                DisplaySource { id: "1".into(), name: "Built-in".into(), main: true, x: 0, y: 0, width: 1440, height: 900, pixel_width: 2880, pixel_height: 1800 },
                DisplaySource { id: "2".into(), name: "External".into(), main: false, x: 1440, y: 0, width: 1920, height: 1080, pixel_width: 1920, pixel_height: 1080 },
            ],
            windows: vec![
                WindowSource { id: "0x2a00003".into(), app: "Safari".into(), title: "Checkout".into(), x: 80, y: 60, width: 1200, height: 800, pixel_width: 2400, pixel_height: 1600, pid: Some(10) },
            ],
        };

        // Default picks main display
        let r = resolve_source(&sources, &SourceSelection::main_display(), None).unwrap();
        assert_eq!(r.target.id(), "1");
        assert!(r.fallback_reason.is_none());

        // Env override AGENTREC_DISPLAY works when selection is default
        let r = resolve_source(&sources, &SourceSelection::main_display(), Some("2")).unwrap();
        assert_eq!(r.target.id(), "2");
        assert!(r.fallback_reason.is_none());

        // Explicit display match
        let r = resolve_source(&sources, &SourceSelection::display("2", Some("External".into())), None).unwrap();
        assert_eq!(r.target.id(), "2");
        assert!(r.fallback_reason.is_none());

        // Missing display falls back to main with message
        let r = resolve_source(&sources, &SourceSelection::display("99", Some("Studio Display".into())), None).unwrap();
        assert_eq!(r.target.id(), "1");
        assert_eq!(r.target.kind(), SourceKind::Display);
        assert!(r.fallback_reason.as_deref().unwrap().contains("Studio Display"));

        // Window match (including normalized hex ID)
        let r = resolve_source(&sources, &SourceSelection::window("0x02a00003", None, None), None).unwrap();
        assert_eq!(r.target.kind(), SourceKind::Window);
        assert_eq!(r.target.id(), "0x2a00003");
        assert!(r.fallback_reason.is_none());

        // Closed window falls back to main with message
        let r = resolve_source(&sources, &SourceSelection::window("0xdeadbeef", Some("Code".into()), Some("main.rs".into())), None).unwrap();
        assert_eq!(r.target.kind(), SourceKind::Display);
        assert_eq!(r.target.id(), "1");
        assert!(r.fallback_reason.as_deref().unwrap().contains("Code — main.rs"));

        // Strict resolution errors when missing
        assert!(resolve_strict(&sources, &SourceSelection::window("0xdeadbeef", None, None)).is_err());
        assert!(resolve_strict(&sources, &SourceSelection::display("99", None)).is_err());
    }
}
