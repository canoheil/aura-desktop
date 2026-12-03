//! Aura Desktop — Tauri backend.
//!
//! Phase 1: transparent always-on-top character window, pixel-accurate click-through, drag-to-move,
//! tray menu (show/hide, size, always-on-top, reset position, quit) and persisted settings.
//! Phase 2: Ollama chat (streaming over an IPC channel), in-memory history, Ctrl+Alt+A to open the chat box.

mod ai;
mod chat;
mod commands;
mod cursor;
mod events;
mod geometry;
mod persona;
mod settings;
mod tray;
mod window;

use settings::{AiSettings, SavedPosition, Settings, SCALES};
use std::{
    fmt::Display,
    path::PathBuf,
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc, Mutex,
    },
    thread,
    time::Duration,
};
use tauri::{AppHandle, Emitter, Manager, RunEvent, WebviewWindow, WindowEvent};
use tauri_plugin_global_shortcut::{GlobalShortcutExt, ShortcutState};

pub const MAIN_WINDOW: &str = "main";
/// Global shortcut that opens the chat box (also: click Aura, or the tray menu).
pub const CHAT_SHORTCUT: &str = "Ctrl+Alt+A";
/// Show the window even if the frontend never reports ready (e.g. WebGL failure), so the error is visible.
const REVEAL_FALLBACK: Duration = Duration::from_secs(6);
const SAVE_INTERVAL: Duration = Duration::from_secs(2);

pub struct AppState {
    settings: Mutex<Settings>,
    settings_path: Option<PathBuf>,
    /// Settings changed since the last save.
    dirty: AtomicBool,
    /// The window has been shown for the first time.
    revealed: AtomicBool,
    debug: bool,
    tray: Mutex<Option<tray::Tray>>,
    chat: Arc<chat::ChatService>,
}

impl AppState {
    fn update_settings<T>(&self, f: impl FnOnce(&mut Settings) -> T) -> Option<T> {
        let mut s = self.settings.lock().ok()?;
        let out = f(&mut s);
        self.dirty.store(true, Ordering::Release);
        Some(out)
    }

    fn ai_settings(&self) -> AiSettings {
        self.settings.lock().map(|s| s.ai.clone()).unwrap_or_default()
    }

    fn with_tray(&self, f: impl FnOnce(&tray::Tray)) {
        if let Ok(guard) = self.tray.lock() {
            if let Some(t) = guard.as_ref() {
                f(t);
            }
        }
    }

    fn save_if_dirty(&self) {
        if !self.dirty.swap(false, Ordering::AcqRel) {
            return;
        }
        let (Some(path), Ok(settings)) = (&self.settings_path, self.settings.lock().map(|s| s.clone())) else { return };
        if let Err(e) = settings.save(path) {
            eprintln!("[aura] settings: save failed: {e}");
            self.dirty.store(true, Ordering::Release); // retry next round
        }
    }
}

pub(crate) fn log_err<T, E: Display>(context: &str, result: Result<T, E>) {
    if let Err(e) = result {
        eprintln!("[aura] {context}: {e}");
    }
}

fn main_window(app: &AppHandle) -> Option<WebviewWindow> {
    app.get_webview_window(MAIN_WINDOW)
}

pub(crate) fn reveal_once(win: &WebviewWindow, state: &AppState) -> tauri::Result<()> {
    if state.revealed.swap(true, Ordering::AcqRel) {
        return Ok(());
    }
    win.show()
}

fn set_visible(app: &AppHandle, visible: bool) {
    let Some(win) = main_window(app) else { return };
    log_err("show/hide", if visible { win.show() } else { win.hide() });
    let state = app.state::<AppState>();
    state.revealed.store(true, Ordering::Release);
    state.with_tray(|t| t.set_visible(visible));
    log_err("visibility event", app.emit_to(MAIN_WINDOW, events::EVENT_VISIBILITY, visible));
}

/// Shows Aura (if hidden), focuses her window and tells the frontend to open the chat box.
pub(crate) fn open_chat(app: &AppHandle) {
    set_visible(app, true);
    if let Some(win) = main_window(app) {
        log_err("focus", win.set_focus());
    }
    log_err("open-chat event", app.emit_to(MAIN_WINDOW, events::EVENT_OPEN_CHAT, ()));
}

pub(crate) fn toggle_visibility(app: &AppHandle) {
    let visible = main_window(app).and_then(|w| w.is_visible().ok()).unwrap_or(false);
    set_visible(app, !visible);
}

fn set_scale(app: &AppHandle, scale: f64) {
    let state = app.state::<AppState>();
    if let Some(win) = main_window(app) {
        log_err("resize", window::resize_for_scale(&win, scale));
    }
    state.update_settings(|s| s.scale = scale);
    state.with_tray(|t| t.set_scale(scale));
    log_err("scale event", app.emit_to(MAIN_WINDOW, events::EVENT_SCALE, scale));
}

pub(crate) fn on_menu_event(app: &AppHandle, id: &str) {
    let state = app.state::<AppState>();
    match id {
        tray::ID_TOGGLE => toggle_visibility(app),
        tray::ID_CHAT => open_chat(app),
        tray::ID_ON_TOP => {
            let Some(on) = state.update_settings(|s| {
                s.always_on_top = !s.always_on_top;
                s.always_on_top
            }) else {
                return;
            };
            if let Some(win) = main_window(app) {
                log_err("always on top", win.set_always_on_top(on));
            }
            state.with_tray(|t| t.set_always_on_top(on));
        }
        tray::ID_RESET => {
            let scale = state.settings.lock().map(|s| s.scale).unwrap_or(1.0);
            if let Some(win) = main_window(app) {
                log_err("reset position", window::move_to_default(&win, scale));
                set_visible(app, true);
            }
            state.update_settings(|s| s.position = None);
        }
        tray::ID_QUIT => app.exit(0),
        other => match tray::parse_size_id(other) {
            Some(i) => set_scale(app, SCALES[i]),
            None => eprintln!("[aura] unknown menu id: {other}"),
        },
    }
}

fn setup(app: &mut tauri::App) -> Result<(), Box<dyn std::error::Error>> {
    let settings_path = match app.path().app_config_dir() {
        Ok(dir) => Some(dir.join("settings.json")),
        Err(e) => {
            eprintln!("[aura] no config dir ({e}); settings won't persist");
            None
        }
    };
    let settings = settings_path.as_deref().map(Settings::load).unwrap_or_default();
    let debug = std::env::var("AURA_DEBUG").is_ok_and(|v| v == "1");

    let win = main_window(app.handle()).ok_or("main window missing from tauri.conf.json")?;
    // Fail-safe: start fully click-through; the frontend opts in over Aura's pixels only.
    win.set_ignore_cursor_events(true)?;
    window::apply_initial(&win, &settings)?;

    let tray = tray::create(app.handle(), &settings)?;
    app.manage(AppState {
        settings: Mutex::new(settings),
        settings_path,
        dirty: AtomicBool::new(false),
        revealed: AtomicBool::new(false),
        debug,
        tray: Mutex::new(Some(tray)),
        chat: Arc::new(chat::ChatService::new()),
    });

    cursor::spawn(app.handle().clone());

    // Registered here (not in the plugin builder) so a shortcut taken by another app is only logged
    // instead of failing the whole startup.
    log_err(
        &format!("register {CHAT_SHORTCUT}"),
        app.global_shortcut().on_shortcut(CHAT_SHORTCUT, |app, _shortcut, event| {
            if event.state == ShortcutState::Pressed {
                open_chat(app);
            }
        }),
    );

    let handle = app.handle().clone();
    log_err(
        "spawn background thread",
        thread::Builder::new().name("aura-background".into()).spawn(move || {
            let mut waited = Duration::ZERO;
            loop {
                thread::sleep(SAVE_INTERVAL);
                waited += SAVE_INTERVAL;
                let state = handle.state::<AppState>();
                if waited >= REVEAL_FALLBACK {
                    if let Some(win) = main_window(&handle) {
                        log_err("fallback reveal", reveal_once(&win, &state));
                    }
                }
                state.save_if_dirty();
            }
        }),
    );
    Ok(())
}

pub fn run() {
    let app = tauri::Builder::default()
        .plugin(tauri_plugin_global_shortcut::Builder::new().build())
        .invoke_handler(tauri::generate_handler![
            commands::get_app_state,
            commands::frontend_ready,
            commands::set_click_through,
            commands::chat_send,
            commands::chat_cancel,
            commands::history_list,
            commands::history_clear,
            commands::ai_status,
            commands::ai_models,
            commands::ai_model_caps
        ])
        .setup(setup)
        .on_window_event(|win, event| {
            if win.label() != MAIN_WINDOW {
                return;
            }
            if let WindowEvent::Moved(p) = event {
                if let Some(state) = win.try_state::<AppState>() {
                    state.update_settings(|s| s.position = Some(SavedPosition { x: p.x, y: p.y }));
                }
            }
        })
        .build(tauri::generate_context!())
        .expect("failed to build Aura");

    app.run(|app, event| {
        if let RunEvent::Exit = event {
            if let Some(state) = app.try_state::<AppState>() {
                state.save_if_dirty();
            }
        }
    });
}
