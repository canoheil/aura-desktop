//! Aura Desktop — Tauri backend.
//!
//! Phase 1: transparent always-on-top character window, pixel-accurate click-through, drag-to-move,
//! tray menu (show/hide, size, always-on-top, reset position, quit) and persisted settings.
//! Phase 2: Ollama chat (streaming over an IPC channel), in-memory history, Ctrl+Alt+A to open the chat box;
//! settings window (AI tab), first-run setup (find Ollama, pick or download a model) and the personality test.
//! Phase 3: token calibration, context budget, "fresh start", long-message guard, mood, "be brief", persona
//! tab (the user's own notes).
//! Phase 4: memory — the conversation in SQLite (continues after a restart), facts and a running summary
//! from a background memory pass, the `memory` prompt block, the memory tab.
//! Phase 5: tool calling — reminders (fired by the background thread), the memory tool, system info;
//! permissions with a confirm bubble.

mod ai;
mod chat;
mod commands;
mod cursor;
mod events;
mod geometry;
mod memory;
mod persona;
mod probe;
mod settings;
mod tasks;
mod tokens;
mod tools;
mod tray;
mod window;

use chat::ChatConfig;
use persona::Mood;
use settings::{Permission, SavedPosition, Settings, SCALES};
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
use tauri::{AppHandle, Emitter, Manager, RunEvent, WebviewUrl, WebviewWindow, WebviewWindowBuilder, WindowEvent};
use tauri_plugin_global_shortcut::{GlobalShortcutExt, ShortcutState};

pub const MAIN_WINDOW: &str = "main";
/// Normal (decorated) window, created on demand from settings.html.
pub const SETTINGS_WINDOW: &str = "settings";
/// Global shortcut that opens the chat box (also: click Aura, or the tray menu).
pub const CHAT_SHORTCUT: &str = "Ctrl+Alt+A";
/// Show the window even if the frontend never reports ready (e.g. WebGL failure), so the error is visible.
const REVEAL_FALLBACK: Duration = Duration::from_secs(6);
const SAVE_INTERVAL: Duration = Duration::from_secs(2);
/// The settings window starts hidden (no white flash) and is shown by `frontend_ready`, or after this.
const SETTINGS_REVEAL_FALLBACK: Duration = Duration::from_secs(4);
/// Idle time after a reply before the memory pass reads the new messages.
pub(crate) const MEMORY_IDLE: Duration = Duration::from_secs(120);
/// Work left over from the last session waits this long after startup (Ollama may still be starting).
const MEMORY_STARTUP_DELAY: Duration = Duration::from_secs(30);
/// WebView2 arguments; must equal `additionalBrowserArgs` of the main window in tauri.conf.json (windows of
/// one app share a WebView2 environment, which fails on different arguments). wry's defaults, plus sound
/// without a click first (a reminder's "ding" after a restart).
const BROWSER_ARGS: &str = "--disable-features=msWebOOUI,msPdfOOUI,msSmartScreenProtection --autoplay-policy=no-user-gesture-required";
/// Reminders fire only once the main window has been up this long (its listeners must be ready).
const REMINDER_START_DELAY: Duration = Duration::from_secs(4);
/// A reminder fired more than this after its time (the app wasn't running) says it's late.
const REMINDER_LATE_MS: i64 = 120_000;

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
    /// The running model download (one at a time).
    pull: tasks::TaskSlot,
    /// The running personality test (one at a time).
    probe: tasks::TaskSlot,
    /// The scheduled or running memory pass (sending a message cancels it).
    memory_pass: tasks::TaskSlot,
    /// Tab the settings window should show when it opens (e.g. "memory" from the hint).
    settings_tab: Mutex<Option<String>>,
    /// Last known Ollama status, to emit `EVENT_AI_STATUS` only on changes.
    ai_status: Mutex<Option<commands::AiStatus>>,
    /// Last mood sent to the main window, to emit `EVENT_MOOD` only on changes.
    mood: Mutex<Option<Mood>>,
}

impl AppState {
    fn update_settings<T>(&self, f: impl FnOnce(&mut Settings) -> T) -> Option<T> {
        let mut s = self.settings.lock().ok()?;
        let out = f(&mut s);
        self.dirty.store(true, Ordering::Release);
        Some(out)
    }

    fn ai_settings(&self) -> settings::AiSettings {
        self.settings.lock().map(|s| s.ai.clone()).unwrap_or_default()
    }

    fn chat_config(&self) -> ChatConfig {
        self.settings.lock().map(|s| ChatConfig { ai: s.ai.clone(), persona: s.persona.clone(), tools: s.tools.clone() }).unwrap_or_default()
    }

    fn settings_snapshot(&self) -> Settings {
        self.settings.lock().map(|s| s.clone()).unwrap_or_default()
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

/// Opens (or brings to front) the settings window. Must not run inside a synchronous command: creating a
/// window there deadlocks on Windows (callers: tray menu, setup, the async `settings_open`).
pub(crate) fn open_settings(app: &AppHandle) {
    open_settings_at(app, None);
}

/// Opens (or focuses) the settings window, on `tab` if given ("ai", "persona", "memory").
pub(crate) fn open_settings_at(app: &AppHandle, tab: Option<String>) {
    if let Some(tab) = tab {
        let open = app.get_webview_window(SETTINGS_WINDOW).is_some();
        if open {
            log_err("settings tab event", app.emit_to(SETTINGS_WINDOW, events::EVENT_SETTINGS_TAB, tab));
        } else if let Ok(mut pending) = app.state::<AppState>().settings_tab.lock() {
            *pending = Some(tab);
        }
    }
    if let Some(win) = app.get_webview_window(SETTINGS_WINDOW) {
        log_err("settings unminimize", win.unminimize());
        log_err("settings show", win.show());
        log_err("settings focus", win.set_focus());
        return;
    }
    let built = WebviewWindowBuilder::new(app, SETTINGS_WINDOW, WebviewUrl::App("settings.html".into()))
        .title("Aura · تنظیمات")
        .inner_size(800.0, 640.0)
        .min_inner_size(640.0, 520.0)
        .center()
        .theme(Some(tauri::Theme::Dark))
        .visible(false)
        .additional_browser_args(BROWSER_ARGS)
        .build();
    match built {
        Ok(win) => {
            tauri::async_runtime::spawn(async move {
                tokio::time::sleep(SETTINGS_REVEAL_FALLBACK).await;
                // Err = the window was already closed.
                if win.is_visible().is_ok_and(|v| !v) {
                    log_err("settings fallback show", win.show());
                }
            });
        }
        Err(e) => eprintln!("[aura] cannot open the settings window: {e}"),
    }
}

/// Tells every window the settings changed.
pub(crate) fn emit_settings(app: &AppHandle) {
    let settings = app.state::<AppState>().settings_snapshot();
    log_err("settings event", app.emit(events::EVENT_SETTINGS_CHANGED, settings));
}

/// Saves a model that was picked automatically (empty setting) so the next turn doesn't pick again.
pub(crate) fn remember_model(app: &AppHandle, model: String) {
    let state = app.state::<AppState>();
    let changed = state.update_settings(|s| {
        if s.ai.model.is_empty() {
            s.ai.model = model;
            true
        } else {
            false
        }
    });
    if changed == Some(true) {
        emit_settings(app);
    }
}

/// Shows Aura without opening the chat box (first hello after the setup).
pub(crate) fn show_aura(app: &AppHandle) {
    set_visible(app, true);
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
        tray::ID_SETTINGS => open_settings(app),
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

/// Schedules the memory pass after `delay` (zero = now), replacing a scheduled or running one.
pub(crate) fn schedule_memory_pass(app: &AppHandle, delay: Duration) {
    let state = app.state::<AppState>();
    if state.chat.store().is_none() {
        return;
    }
    let (job, token) = state.memory_pass.begin();
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        let state = app.state::<AppState>();
        let waited = tokio::select! {
            biased;
            _ = token.cancelled() => false,
            _ = tokio::time::sleep(delay) => true,
        };
        if waited {
            run_memory_pass(&app, &state, &token).await;
        }
        state.memory_pass.finish(job);
    });
}

async fn run_memory_pass(app: &AppHandle, state: &AppState, token: &tokio_util::sync::CancellationToken) {
    let Some(store) = state.chat.store() else { return };
    if !memory::has_work(store) {
        return;
    }
    let conf = state.chat_config();
    let provider = match commands::provider_for(&conf.ai) {
        Ok(p) => p,
        Err(e) => {
            eprintln!("[aura] memory pass: {e}");
            return;
        }
    };
    let now = chrono::Local::now();
    match memory::run_pass(&state.chat, &provider, &conf, *now.offset(), now.timestamp_millis(), token).await {
        Ok(report) => {
            if report.folded {
                eprintln!("[aura] memory: summary updated");
            }
            if !report.learned.is_empty() {
                eprintln!("[aura] memory: learned {} fact(s)", report.learned.len());
                let facts = report.learned.into_iter().map(|f| f.text).collect();
                log_err("memory learned event", app.emit_to(MAIN_WINDOW, events::EVENT_MEMORY_LEARNED, events::MemoryLearned { facts }));
            }
            if report.changed {
                emit_memory_changed(app, false);
            }
        }
        Err(e) if e.kind == ai::types::ErrorKind::Cancelled => {}
        Err(e) => eprintln!("[aura] memory pass: {e}"),
    }
}

/// "همیشه" in the confirm bubble: these tools run without asking from now on.
pub(crate) fn allow_tools(app: &AppHandle, names: &[String]) {
    let state = app.state::<AppState>();
    state.update_settings(|s| {
        for name in names {
            s.tools.permissions.insert(name.clone(), Permission::Auto);
        }
    });
    emit_settings(app);
}

/// After a tool ran in a turn: what the rest of the app has to know (the memory tab, the "یادم موند ✓" hint).
pub(crate) fn after_tool(app: &AppHandle, tool: &str, info: &serde_json::Value) {
    if tool == tools::MEMORY {
        if info["action"] == "remember" && info["new"] == true {
            let facts = info["fact"].as_str().map(|f| vec![f.to_string()]).unwrap_or_default();
            log_err("memory learned event", app.emit_to(MAIN_WINDOW, events::EVENT_MEMORY_LEARNED, events::MemoryLearned { facts }));
        }
        emit_memory_changed(app, false);
    }
}

/// Reminders due by now: Aura is shown and says them (`EVENT_REMINDER`); each also joins the conversation,
/// later if a turn is running (`pending` keeps those until then).
fn fire_due_reminders(app: &AppHandle, state: &AppState, pending: &mut Vec<(String, i64)>) {
    pending.retain(|(text, ts)| !state.chat.add_notice(text, *ts));
    let Some(store) = state.chat.store() else { return };
    let now = commands::local_clock().ts_ms;
    // A cheap read every tick; the write only when something is due.
    let due = match store.next_reminder_due() {
        Ok(Some(t)) if t <= now => store.take_due_reminders(now),
        Ok(_) => return,
        Err(e) => Err(e),
    };
    let due = match due {
        Ok(d) => d,
        Err(e) => {
            eprintln!("[aura] reminders: {e}");
            return;
        }
    };
    for r in due {
        let late = now - r.due_at > REMINDER_LATE_MS;
        let message = tools::reminder::notice_text(&r.text, late);
        eprintln!("[aura] reminder {} is due", r.id);
        show_aura(app);
        let payload = events::ReminderDue { id: r.id, text: r.text, message: message.clone(), due_at: r.due_at, late };
        log_err("reminder event", app.emit_to(MAIN_WINDOW, events::EVENT_REMINDER, payload));
        if !state.chat.add_notice(&message, now) {
            pending.push((message, now));
        }
    }
}

pub(crate) fn emit_memory_changed(app: &AppHandle, conversation_cleared: bool) {
    log_err("memory changed event", app.emit(events::EVENT_MEMORY_CHANGED, events::MemoryChanged { conversation_cleared }));
}

/// `%APPDATA%\aura-desktop\aura.db`; if it can't be opened at all, an in-memory database for this session.
fn open_memory_store(app: &tauri::App) -> Option<Arc<memory::store::Store>> {
    let opened = match app.path().app_data_dir() {
        Ok(dir) => memory::store::Store::open(&dir.join("aura.db")),
        Err(e) => {
            eprintln!("[aura] memory: no data dir ({e})");
            memory::store::Store::open_in_memory()
        }
    };
    match opened.or_else(|e| {
        eprintln!("[aura] memory: database unavailable ({e}); this session won't be remembered");
        memory::store::Store::open_in_memory()
    }) {
        Ok(store) => Some(Arc::new(store)),
        Err(e) => {
            eprintln!("[aura] memory: disabled ({e})");
            None
        }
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
    let first_run = !settings.first_run_done;
    let debug = std::env::var("AURA_DEBUG").is_ok_and(|v| v == "1");

    let win = main_window(app.handle()).ok_or("main window missing from tauri.conf.json")?;
    // Fail-safe: start fully click-through; the frontend opts in over Aura's pixels only.
    win.set_ignore_cursor_events(true)?;
    window::apply_initial(&win, &settings)?;

    let tray = tray::create(app.handle(), &settings)?;
    let store = open_memory_store(app);
    let memory_pending = store.as_deref().is_some_and(memory::has_work);
    let chat = match store {
        Some(store) => chat::ChatService::with_store(store),
        None => chat::ChatService::new(),
    };
    app.manage(AppState {
        settings: Mutex::new(settings),
        settings_path,
        dirty: AtomicBool::new(false),
        revealed: AtomicBool::new(false),
        debug,
        tray: Mutex::new(Some(tray)),
        chat: Arc::new(chat),
        pull: tasks::TaskSlot::default(),
        probe: tasks::TaskSlot::default(),
        memory_pass: tasks::TaskSlot::default(),
        settings_tab: Mutex::new(None),
        ai_status: Mutex::new(None),
        mood: Mutex::new(None),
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
            let mut pending_notices = Vec::new();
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
                publish_mood(&handle, &state);
                if waited >= REMINDER_START_DELAY && state.revealed.load(Ordering::Acquire) {
                    fire_due_reminders(&handle, &state, &mut pending_notices);
                }
            }
        }),
    );
    if memory_pending {
        schedule_memory_pass(app.handle(), MEMORY_STARTUP_DELAY);
    }
    // First run: the setup screen (find Ollama, pick or download a model) opens next to Aura.
    if first_run {
        open_settings(app.handle());
    }
    Ok(())
}

/// Tells the main window when Aura's mood changed (replies, the 10-minute fade, night time).
fn publish_mood(app: &AppHandle, state: &AppState) {
    let clock = commands::local_clock();
    let mood = state.chat.mood(clock.local, clock.ts_ms);
    let changed = match state.mood.lock() {
        Ok(mut last) => last.replace(mood) != Some(mood),
        Err(_) => false,
    };
    if changed {
        log_err("mood event", app.emit_to(MAIN_WINDOW, events::EVENT_MOOD, mood));
    }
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
            commands::history_fresh_start,
            commands::chat_budget,
            commands::mood_get,
            commands::ai_status,
            commands::ai_models,
            commands::ai_model_caps,
            commands::ai_pull_model,
            commands::ai_pull_cancel,
            commands::ai_test_model,
            commands::ai_test_cancel,
            commands::settings_get,
            commands::settings_set,
            commands::settings_open,
            commands::settings_pending_tab,
            commands::open_external,
            commands::memory_get,
            commands::memory_fact_add,
            commands::memory_fact_update,
            commands::memory_fact_delete,
            commands::memory_clear,
            commands::tool_confirm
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

#[cfg(test)]
mod tests {
    #[test]
    fn every_window_gets_the_same_webview_arguments() {
        let conf: serde_json::Value = serde_json::from_str(include_str!("../tauri.conf.json")).unwrap();
        assert_eq!(conf["app"]["windows"][0]["additionalBrowserArgs"], super::BROWSER_ARGS);
    }
}
