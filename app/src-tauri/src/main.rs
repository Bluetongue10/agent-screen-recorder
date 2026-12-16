mod actions;
mod commands;
mod hotkeys;
mod media;
mod state;

use std::sync::{Arc, Mutex};
use tauri::{WebviewUrl, WebviewWindowBuilder};

fn main() {
    if hotkeys::send("panel") {
        return;
    }
    tauri::Builder::default()
        .plugin(hotkeys::plugin())
        .manage::<actions::Shared>(Arc::new(Mutex::new(state::Core::new())))
        .invoke_handler(tauri::generate_handler![
            commands::get_state,
            commands::get_setup,
            commands::set_settings,
            commands::list_library,
            commands::open_bundle,
            commands::load_bundle,
            commands::start_recording,
            commands::stop_recording,
            commands::toggle_pause,
            commands::toggle_draw,
            commands::toggle_overlay,
            commands::cancel_countdown,
            commands::mark,
            commands::go_idle,
            commands::retry,
            commands::draw_commit,
            commands::draw_undo,
            commands::draw_clear,
            commands::copy_for_agent,
            commands::copy_text,
            commands::reveal,
            commands::export_captions,
            commands::set_title,
            commands::set_mark_label,
            commands::attach_transcript,
            commands::import_media,
            commands::media_base,
        ])
        .setup(|app| {
            let handle = app.handle().clone();
            media::serve();
            WebviewWindowBuilder::new(app, "panel", WebviewUrl::App("index.html".into()))
                .title("agentrec")
                .inner_size(1280.0, 800.0)
                .min_inner_size(960.0, 640.0)
                .decorations(false)
                .build()?;
            hotkeys::register(&handle);
            hotkeys::serve(handle.clone());
            actions::spawn_ticker(handle.clone());
            std::thread::spawn(move || {
                if let Err(e) = actions::engine() {
                    eprintln!("agentrec: transcriber not ready: {e:#}");
                }
                actions::emit_state(&handle);
            });
            Ok(())
        })
        .run(tauri::generate_context!())
        .expect("run agentrec");
}
