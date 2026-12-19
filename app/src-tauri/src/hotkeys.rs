//! Global shortcuts (XGrabKey on X11, RegisterEventHotKey on macOS, through tauri-plugin-global-shortcut)
//! and the local socket the `agentrec` CLI control commands talk to.

use crate::actions::{self, core, dispatch};
use crate::shortcuts::{Bindings, Entry, Refusal, Registrar, Shortcuts, MAC};
use agentrec_media::recorder::Input;
use std::io::{BufRead, BufReader, Write};
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::PathBuf;
use std::sync::Mutex;
use tauri::AppHandle;
use tauri_plugin_global_shortcut::{GlobalShortcutExt, Shortcut, ShortcutState};

static ERRORS: Mutex<Vec<String>> = Mutex::new(Vec::new());

pub fn errors() -> Vec<String> {
    ERRORS.lock().unwrap().clone()
}

/// Registering waits for the main thread, so only startup and the synchronous commands, which run
/// there, may lock this. A key press must not.
static BINDINGS: Mutex<Bindings> = Mutex::new(Bindings::new());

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
    tauri_plugin_global_shortcut::Builder::new().build()
}

impl Registrar for AppHandle {
    fn register(&self, shortcut: Shortcut, action: &'static str) -> Result<(), String> {
        let pressed = move |app: &AppHandle, _: &Shortcut, event: tauri_plugin_global_shortcut::ShortcutEvent| {
            if event.state() == ShortcutState::Pressed {
                let app = app.clone();
                std::thread::spawn(move || run_action(&app, action));
            }
        };
        self.global_shortcut().on_shortcut(shortcut, pressed).map_err(|e| e.to_string())
    }

    /// One at a time, because the plugin's `unregister_all` deadlocks with a key press on X11: it
    /// waits for the X11 thread while holding the lock that thread's handler needs.
    fn unregister(&self, shortcut: Shortcut) {
        if let Err(e) = self.global_shortcut().unregister(shortcut) {
            eprintln!("agentrec: cannot release {shortcut}: {e}");
        }
    }
}

fn saved(app: &AppHandle) -> Shortcuts {
    core(app).lock().unwrap().settings.shortcuts.clone()
}

/// Registers the saved shortcuts.
pub fn register(app: &AppHandle) {
    BINDINGS.lock().unwrap().bind(app, &saved(app), MAC);
}

/// Lets every key press reach the panel until `register` or `change`.
pub fn release(app: &AppHandle) {
    BINDINGS.lock().unwrap().release(app);
}

/// Registers `wanted` in place of the saved shortcuts and returns the set to save.
pub fn change(app: &AppHandle, wanted: &Shortcuts) -> Result<Shortcuts, Refusal> {
    BINDINGS.lock().unwrap().change(app, &saved(app), wanted, MAC)
}

pub fn entries(app: &AppHandle) -> Vec<Entry> {
    BINDINGS.lock().unwrap().entries(&saved(app), MAC)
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
