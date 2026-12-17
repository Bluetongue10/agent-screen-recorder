//! Global chords (XGrabKey on X11 through tauri-plugin-global-shortcut) and
//! the local socket the `agentrec` CLI control commands talk to.

use crate::actions::{self, dispatch};
use agentrec_media::recorder::Input;
use std::io::{BufRead, BufReader, Write};
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::PathBuf;
use std::sync::Mutex;
use tauri::AppHandle;
use tauri_plugin_global_shortcut::{Code, GlobalShortcutExt, Modifiers, Shortcut, ShortcutState};

static ERRORS: Mutex<Vec<String>> = Mutex::new(Vec::new());

pub fn errors() -> Vec<String> {
    ERRORS.lock().unwrap().clone()
}

const CHORD: Modifiers = Modifiers::CONTROL.union(Modifiers::ALT).union(Modifiers::SHIFT);

pub const BINDINGS: [(Code, &str); 6] = [
    (Code::Space, "toggle"),
    (Code::KeyD, "draw"),
    (Code::KeyP, "pause"),
    (Code::KeyM, "mark"),
    (Code::KeyT, "overlay"),
    (Code::KeyA, "panel"),
];

pub fn run_action(app: &AppHandle, action: &str) -> bool {
    match action {
        "toggle" => dispatch(app, Input::Toggle),
        "start" => dispatch(app, Input::Start),
        "stop" => dispatch(app, Input::Stop),
        "draw" => dispatch(app, Input::ToggleDraw),
        "pause" => dispatch(app, Input::TogglePause),
        "mark" => actions::mark(app, None),
        "overlay" => {
            actions::toggle_overlay(app);
            true
        }
        "panel" => {
            actions::show_panel(app);
            true
        }
        _ => false,
    }
}

pub fn plugin() -> tauri::plugin::TauriPlugin<tauri::Wry> {
    tauri_plugin_global_shortcut::Builder::new()
        .with_handler(|app, shortcut, event| {
            if event.state() != ShortcutState::Pressed {
                return;
            }
            if let Some((_, action)) = BINDINGS.iter().find(|(code, _)| shortcut.matches(CHORD, *code)) {
                let (app, action) = (app.clone(), *action);
                std::thread::spawn(move || run_action(&app, action));
            }
        })
        .build()
}

pub fn countdown_escape(app: &AppHandle, active: bool) {
    let key = Shortcut::new(None, Code::Escape);
    if active {
        if let Err(e) = app.global_shortcut().on_shortcut(key, |app, _, event| {
            if event.state() == ShortcutState::Pressed {
                let app = app.clone();
                std::thread::spawn(move || dispatch(&app, Input::Cancel));
            }
        }) {
            actions::toast(app, "Esc is unavailable", &e.to_string());
        }
    } else {
        let _ = app.global_shortcut().unregister(key);
    }
}

pub fn register(app: &AppHandle) {
    for (code, action) in BINDINGS {
        if let Err(e) = app.global_shortcut().register(Shortcut::new(Some(CHORD), code)) {
            ERRORS.lock().unwrap().push(format!("Ctrl+Alt+Shift+{code:?} ({action}): {e}"));
        }
    }
}

pub fn socket_path() -> PathBuf {
    let dir = std::env::var_os("XDG_RUNTIME_DIR").map(PathBuf::from).unwrap_or_else(std::env::temp_dir);
    dir.join("agentrec.sock")
}

/// Hand `action` to a running instance. Returns false when none is listening.
pub fn send(action: &str) -> bool {
    let Ok(mut s) = UnixStream::connect(socket_path()) else { return false };
    let _ = writeln!(s, "{action}");
    let mut reply = String::new();
    let _ = BufReader::new(s).read_line(&mut reply);
    true
}

pub fn serve(app: AppHandle) {
    let path = socket_path();
    let _ = std::fs::remove_file(&path);
    let Ok(listener) = UnixListener::bind(&path) else {
        ERRORS.lock().unwrap().push(format!("control socket {}", path.display()));
        return;
    };
    std::thread::spawn(move || {
        for stream in listener.incoming().flatten() {
            let app = app.clone();
            std::thread::spawn(move || {
                let mut line = String::new();
                let mut reader = BufReader::new(&stream);
                if reader.read_line(&mut line).is_ok() {
                    let ok = run_action(&app, line.trim());
                    let mut w = &stream;
                    let _ = writeln!(w, "{}", if ok { "ok" } else { "ignored" });
                }
            });
        }
    });
}
