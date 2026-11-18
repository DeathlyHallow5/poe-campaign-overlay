//! PoE Campaign Overlay - Tauri backend.
//!
//! * tails Path of Exile's Client.txt (read-only) and emits area / level events
//! * keeps a transparent always-on-top window that ignores mouse clicks
//! * global hotkeys: Alt+F1 show/hide, Alt+F2 settings, Alt+PgDn / Alt+PgUp steps

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::Duration;

use poe_log::{candidate_log_paths, parse_line, LogEvent, Tailer};
use serde::Serialize;
use tauri::{AppHandle, Emitter, Manager, State, WebviewWindow};
use tauri_plugin_global_shortcut::{Code, GlobalShortcutExt, Modifiers, Shortcut, ShortcutState};

#[derive(Default)]
struct WatchState {
    stop: Mutex<Option<Arc<AtomicBool>>>,
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct AreaPayload {
    area_id: String,
    area_level: u32,
    replay: bool,
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct LevelPayload {
    name: String,
    class: String,
    level: u32,
    replay: bool,
}

fn emit_event(app: &AppHandle, ev: LogEvent, replay: bool) {
    match ev {
        LogEvent::AreaGenerated { area_level, area_id } => {
            let _ = app.emit("poe-area", AreaPayload { area_id, area_level, replay });
        }
        LogEvent::LevelUp { name, class, level } => {
            let _ = app.emit("poe-level", LevelPayload { name, class, level, replay });
        }
    }
}

#[tauri::command]
fn detect_log_paths() -> Vec<String> {
    candidate_log_paths()
        .into_iter()
        .map(|p| p.to_string_lossy().to_string())
        .collect()
}

/// Start (or restart) following the given Client.txt.
#[tauri::command]
fn start_watcher(app: AppHandle, state: State<WatchState>, path: String) -> Result<String, String> {
    let path = resolve_log_path(path.trim().trim_matches('"'));
    let (mut tailer, initial) =
        Tailer::open(&path, 2 * 1024 * 1024).map_err(|e| format!("Не могу открыть {path}: {e}"))?;

    // stop previous watcher
    if let Some(old) = state.stop.lock().unwrap().take() {
        old.store(true, Ordering::Relaxed);
    }
    let stop = Arc::new(AtomicBool::new(false));
    *state.stop.lock().unwrap() = Some(stop.clone());

    // Replay: only the latest area and latest level, so the UI knows where we are.
    let mut last_area = None;
    let mut last_level = None;
    for line in &initial {
        match parse_line(line) {
            Some(e @ LogEvent::AreaGenerated { .. }) => last_area = Some(e),
            Some(e @ LogEvent::LevelUp { .. }) => last_level = Some(e),
            None => {}
        }
    }
    if let Some(e) = last_level {
        emit_event(&app, e, true);
    }
    if let Some(e) = last_area {
        emit_event(&app, e, true);
    }

    thread::spawn(move || {
        let mut errors = 0u32;
        while !stop.load(Ordering::Relaxed) {
            match tailer.poll() {
                Ok(lines) => {
                    errors = 0;
                    for line in lines {
                        if let Some(ev) = parse_line(&line) {
                            emit_event(&app, ev, false);
                        }
                    }
                }
                Err(e) => {
                    errors += 1;
                    if errors == 1 {
                        let _ = app.emit("poe-watch-error", e.to_string());
                    }
                }
            }
            thread::sleep(Duration::from_millis(300));
        }
    });
    Ok(path)
}

/// Accept the game folder, its `logs` folder, or the file itself.
fn resolve_log_path(input: &str) -> String {
    let p = std::path::Path::new(input);
    if p.is_dir() {
        for cand in [p.join("logs").join("Client.txt"), p.join("Client.txt")] {
            if cand.is_file() {
                return cand.to_string_lossy().to_string();
            }
        }
    }
    input.to_string()
}

/// true = clicks go through the overlay into the game.
#[tauri::command]
fn set_click_through(window: WebviewWindow, enabled: bool) -> Result<(), String> {
    window.set_ignore_cursor_events(enabled).map_err(|e| e.to_string())
}

pub fn run() {
    tauri::Builder::default()
        .manage(WatchState::default())
        .invoke_handler(tauri::generate_handler![detect_log_paths, start_watcher, set_click_through])
        .setup(|app| {
            let toggle = Shortcut::new(Some(Modifiers::ALT), Code::F1);
            let edit = Shortcut::new(Some(Modifiers::ALT), Code::F2);
            let next = Shortcut::new(Some(Modifiers::ALT), Code::PageDown);
            let prev = Shortcut::new(Some(Modifiers::ALT), Code::PageUp);

            app.handle().plugin(
                tauri_plugin_global_shortcut::Builder::new()
                    .with_handler(move |app, shortcut, event| {
                        if event.state() != ShortcutState::Pressed {
                            return;
                        }
                        if shortcut == &toggle {
                            if let Some(w) = app.get_webview_window("main") {
                                if w.is_visible().unwrap_or(true) {
                                    let _ = w.hide();
                                } else {
                                    let _ = w.show();
                                }
                            }
                        } else if shortcut == &edit {
                            let _ = app.emit("hotkey", "edit");
                        } else if shortcut == &next {
                            let _ = app.emit("hotkey", "next");
                        } else if shortcut == &prev {
                            let _ = app.emit("hotkey", "prev");
                        }
                    })
                    .build(),
            )?;
            let gs = app.global_shortcut();
            for s in [toggle, edit, next, prev] {
                if let Err(e) = gs.register(s) {
                    eprintln!("hotkey {s:?} not registered: {e}");
                }
            }
            Ok(())
        })
        .run(tauri::generate_context!())
        .expect("error while running PoE Campaign Overlay");
}
