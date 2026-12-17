//! Window levels and permissions on macOS.

use objc2::msg_send;
use objc2::runtime::{AnyObject, Bool};
use tauri::WebviewWindow;

/// NSScreenSaverWindowLevel: above the menu bar, the Dock and full-screen apps.
pub const DRAW_LEVEL: isize = 1000;
/// The capsule and transcript stay clickable above the draw surface.
pub const FLOAT_LEVEL: isize = 1001;

/// Keep `w` on every Space, beside full-screen apps, out of Cmd-Tab, at `level`.
pub fn float_everywhere(w: &WebviewWindow, level: isize) {
    let win = w.clone();
    let _ = w.run_on_main_thread(move || {
        let Ok(ns) = win.ns_window() else { return };
        let ns = ns as *mut AnyObject;
        let can_join_all_spaces = 1usize << 0;
        let stationary = 1usize << 4;
        let ignores_cycle = 1usize << 6;
        let full_screen_auxiliary = 1usize << 8;
        unsafe {
            let _: () = msg_send![ns, setLevel: level];
            let _: () = msg_send![ns, setCollectionBehavior: can_join_all_spaces | stationary | ignores_cycle | full_screen_auxiliary];
            let _: () = msg_send![ns, setHidesOnDeactivate: Bool::NO];
        }
    });
}

/// System Settings > Privacy & Security, at the Screen Recording or Microphone list.
pub fn open_privacy(pane: &str) -> std::io::Result<()> {
    let anchor = if pane == "mic" { "Privacy_Microphone" } else { "Privacy_ScreenCapture" };
    std::process::Command::new("open")
        .arg(format!("x-apple.systempreferences:com.apple.preference.security?{anchor}"))
        .spawn()
        .map(|_| ())
}
