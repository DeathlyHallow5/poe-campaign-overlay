//! PoE Campaign Overlay - Tauri backend.
//!
//! * tails Path of Exile's Client.txt (read-only) and emits area / level events
//! * keeps a transparent always-on-top window that ignores mouse clicks
//! * global hotkeys (configurable): Ctrl+Shift+F1 show/hide, Ctrl+Shift+F2 settings,
//!   Ctrl+Shift+PgDn / Ctrl+Shift+PgUp steps

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::Duration;

use poe_log::{candidate_log_paths, line_time, parse_line, LogEvent, Tailer};
use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Emitter, Manager, State, WebviewWindow};
use tauri_plugin_global_shortcut::{GlobalShortcutExt, Shortcut, ShortcutState};

#[derive(Default)]
struct HotkeyState {
    bound: Mutex<Vec<(Shortcut, &'static str)>>,
}

#[derive(Deserialize)]
struct HotkeyConfig {
    toggle: String,
    edit: String,
    next: String,
    prev: String,
}

const DEFAULT_HOTKEYS: [(&str, &str); 4] = [
    ("Ctrl+Shift+F1", "toggle"),
    ("Ctrl+Shift+F2", "edit"),
    ("Ctrl+Shift+PageDown", "next"),
    ("Ctrl+Shift+PageUp", "prev"),
];

/// Replace all global hotkeys. Returns human readable errors (empty = all ok).
fn bind_hotkeys(app: &AppHandle, wanted: &[(String, &'static str)]) -> Vec<String> {
    let gs = app.global_shortcut();
    let state = app.state::<HotkeyState>();
    let mut bound = state.bound.lock().unwrap();
    for (s, _) in bound.drain(..) {
        let _ = gs.unregister(s);
    }
    let mut errors = Vec::new();
    for (text, action) in wanted {
        match text.trim().parse::<Shortcut>() {
            Ok(sc) => match gs.register(sc) {
                Ok(()) => bound.push((sc, *action)),
                Err(e) => errors.push(format!("{text}: занято другой программой ({e})")),
            },
            Err(e) => errors.push(format!("{text}: не понял сочетание ({e})")),
        }
    }
    errors
}

#[tauri::command]
fn set_hotkeys(app: AppHandle, keys: HotkeyConfig) -> Vec<String> {
    bind_hotkeys(
        &app,
        &[(keys.toggle, "toggle"), (keys.edit, "edit"), (keys.next, "next"), (keys.prev, "prev")],
    )
}

#[tauri::command]
fn quit_app(app: AppHandle) {
    app.exit(0);
}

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
    if let Some(t) = initial.iter().rev().find_map(|l| line_time(l)) {
        let _ = app.emit("poe-log-time", t.to_string());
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
                    if errors > 0 {
                        let _ = app.emit("poe-watch-ok", ());
                    }
                    errors = 0;
                    if let Some(t) = lines.iter().rev().find_map(|l| line_time(l)) {
                        let _ = app.emit("poe-log-time", t.to_string());
                    }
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
            thread::sleep(Duration::from_millis(100));
        }
    });
    Ok(path)
}

#[tauri::command]
fn build_variant() -> &'static str {
    if cfg!(feature = "exileapi") {
        "exileapi"
    } else {
        "log"
    }
}

#[derive(Default)]
struct BridgeWatch {
    #[cfg_attr(not(feature = "exileapi"), allow(dead_code))]
    stop: Mutex<Option<Arc<AtomicBool>>>,
}

/// ExileApi variant: follow the state file of the CampaignOverlayBridge plugin.
/// Returns the file path. In the normal build this is an error.
#[tauri::command]
fn start_bridge(app: AppHandle, state: State<BridgeWatch>) -> Result<String, String> {
    #[cfg(feature = "exileapi")]
    {
        bridge_watch::start(app, &state)
    }
    #[cfg(not(feature = "exileapi"))]
    {
        let _ = (app, state);
        Err("эта сборка без поддержки ExileApi".into())
    }
}

#[cfg(feature = "exileapi")]
mod bridge_watch {
    use super::*;
    use poe_log::bridge::{default_bridge_path, diff_bridge, parse_bridge, BridgeChange, BridgeState};
    use std::time::SystemTime;

    /// ExileApi writes ~10 times per second; older data = plugin/ExileApi not running.
    const STALE: Duration = Duration::from_secs(3);

    pub fn start(app: AppHandle, state: &BridgeWatch) -> Result<String, String> {
        let path = default_bridge_path().ok_or("нет переменной LOCALAPPDATA")?;
        if let Some(old) = state.stop.lock().unwrap().take() {
            old.store(true, Ordering::Relaxed);
        }
        let stop = Arc::new(AtomicBool::new(false));
        *state.stop.lock().unwrap() = Some(stop.clone());
        let shown = path.to_string_lossy().to_string();

        thread::spawn(move || {
            let mut last: Option<BridgeState> = None;
            let mut status = "";
            while !stop.load(Ordering::Relaxed) {
                let fresh = std::fs::metadata(&path)
                    .and_then(|m| m.modified())
                    .map(|t| SystemTime::now().duration_since(t).unwrap_or_default() < STALE)
                    .unwrap_or(false);
                let new_status = if fresh { "ok" } else if path.exists() { "stale" } else { "missing" };
                if new_status != status {
                    status = new_status;
                    let _ = app.emit("poe-bridge-status", status);
                }
                if fresh {
                    if let Ok(text) = std::fs::read_to_string(&path) {
                        let cur = parse_bridge(&text);
                        let replay = last.is_none();
                        for ch in diff_bridge(last.as_ref(), &cur) {
                            let ev = match ch {
                                BridgeChange::Area { area_id, area_level } => {
                                    LogEvent::AreaGenerated { area_level, area_id }
                                }
                                BridgeChange::Level { name, level } => {
                                    LogEvent::LevelUp { name, class: String::new(), level }
                                }
                            };
                            emit_event(&app, ev, replay);
                        }
                        if cur.in_game {
                            last = Some(cur);
                        } else if let Some(l) = last.as_mut() {
                            l.in_game = false;
                        }
                    }
                }
                thread::sleep(Duration::from_millis(100));
            }
        });
        Ok(shown)
    }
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
        .manage(HotkeyState::default())
        .manage(BridgeWatch::default())
        .invoke_handler(tauri::generate_handler![
            detect_log_paths,
            start_watcher,
            set_click_through,
            set_hotkeys,
            quit_app,
            build_variant,
            start_bridge
        ])
        .setup(|app| {
            app.handle().plugin(
                tauri_plugin_global_shortcut::Builder::new()
                    .with_handler(move |app, shortcut, event| {
                        if event.state() != ShortcutState::Pressed {
                            return;
                        }
                        let action = {
                            let state = app.state::<HotkeyState>();
                            let bound = state.bound.lock().unwrap();
                            bound.iter().find(|(s, _)| s == shortcut).map(|(_, a)| *a)
                        };
                        match action {
                            Some("toggle") => {
                                if let Some(w) = app.get_webview_window("main") {
                                    if w.is_visible().unwrap_or(true) {
                                        let _ = w.hide();
                                    } else {
                                        let _ = w.show();
                                    }
                                }
                            }
                            Some(a) => {
                                let _ = app.emit("hotkey", a);
                            }
                            None => {}
                        }
                    })
                    .build(),
            )?;
            let defaults: Vec<(String, &'static str)> =
                DEFAULT_HOTKEYS.iter().map(|(k, a)| (k.to_string(), *a)).collect();
            for e in bind_hotkeys(app.handle(), &defaults) {
                eprintln!("hotkey: {e}");
            }
            Ok(())
        })
        .run(tauri::generate_context!())
        .expect("error while running PoE Campaign Overlay");
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_hotkeys_parse() {
        for (k, _) in DEFAULT_HOTKEYS {
            assert!(k.parse::<Shortcut>().is_ok(), "{k}");
        }
        assert!("Alt+F1".parse::<Shortcut>().is_ok());
        assert!("Ctrl+Shift+H".parse::<Shortcut>().is_ok());
        assert!("Ctrl+Banana".parse::<Shortcut>().is_err());
    }
}
