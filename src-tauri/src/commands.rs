//! IPC commands called from src/lib/ipc/index.ts.

use crate::ai::{
    ollama::{clean_model_name, normalize_base_url, OllamaProvider},
    types::{AiError, ChatEvent, ErrorKind, ModelCaps, ModelInfo, PullPhase, PullProgress},
    ChatProvider,
};
use crate::chat::{Budget, Clock, HistoryView};
use crate::memory::{
    self,
    facts::{same_fact, Category, Fact, FactSource},
};
use crate::persona::Mood;
use crate::probe::ProbeEvent;
use crate::settings::{AiSettings, PersonaSettings, Settings, SettingsPatch};
use crate::tools::Answer;
use crate::{events, log_err, AppState, MAIN_WINDOW};
use serde::Serialize;
use std::time::{Duration, Instant};
use tauri::{ipc::Channel, AppHandle, Emitter, Manager, State, WebviewWindow};

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AppStatePayload {
    scale: f64,
    debug: bool,
}

#[tauri::command]
pub fn get_app_state(state: State<'_, AppState>) -> AppStatePayload {
    let scale = state.settings.lock().map(|s| s.scale).unwrap_or(1.0);
    AppStatePayload { scale, debug: state.debug }
}

/// First frame is on screen → reveal the window (both windows start hidden to avoid an empty/white flash).
#[tauri::command]
pub fn frontend_ready(window: WebviewWindow, state: State<'_, AppState>) -> Result<(), String> {
    if window.label() != MAIN_WINDOW {
        window.show().map_err(|e| e.to_string())?;
        return window.set_focus().map_err(|e| e.to_string());
    }
    crate::reveal_once(&window, &state).map_err(|e| e.to_string())
}

#[tauri::command]
pub fn set_click_through(window: WebviewWindow, ignore: bool) -> Result<(), String> {
    window.set_ignore_cursor_events(ignore).map_err(|e| e.to_string())
}

// ───────────────────────────── chat & AI (phase 2) ─────────────────────────────

pub(crate) fn provider_for(cfg: &AiSettings) -> Result<OllamaProvider, AiError> {
    OllamaProvider::new(&cfg.base_url, Duration::from_secs(cfg.timeout_secs.into()))
}

/// The saved AI settings, optionally pointed at another server: the settings window checks an address
/// before it is saved.
fn ai_settings_for(state: &AppState, base_url: Option<String>) -> AiSettings {
    let mut cfg = state.ai_settings();
    if let Some(url) = base_url.filter(|u| !u.trim().is_empty()) {
        cfg.base_url = normalize_base_url(&url);
    }
    cfg
}

pub(crate) fn local_clock() -> Clock {
    let now = chrono::Local::now();
    Clock { local: now.naive_local(), ts_ms: now.timestamp_millis() }
}

/// Starts a reply; events stream over `on_event` and always end with one `done` or `error`. A running reply
/// is cancelled first.
#[tauri::command]
pub fn chat_send(app: AppHandle, state: State<'_, AppState>, text: String, on_event: Channel<ChatEvent>) -> Result<(), String> {
    if text.trim().is_empty() {
        return Err("empty message".into());
    }
    let conf = state.chat_config();
    let chat = state.chat.clone();
    // Chat has priority over a scheduled or running memory pass (one GPU, one request at a time).
    state.memory_pass.cancel();
    let (turn_id, token) = chat.begin();
    let app_events = app.clone();
    tauri::async_runtime::spawn(async move {
        let emit = move |ev: ChatEvent| {
            if let ChatEvent::ToolDone { tool, ok: true, info } = &ev {
                crate::after_tool(&app_events, tool, info);
            }
            if let Err(e) = on_event.send(ev) {
                eprintln!("[aura] chat: channel send failed: {e}");
            }
        };
        match provider_for(&conf.ai) {
            Ok(provider) => {
                let outcome = chat.run_turn(&provider, &conf, &text, local_clock(), token, &emit).await;
                if let Some(model) = outcome.resolved_model {
                    eprintln!("[aura] chat: using model {model}");
                    crate::remember_model(&app, model);
                }
                if !outcome.always_allow.is_empty() {
                    crate::allow_tools(&app, &outcome.always_allow);
                }
                // Still the newest turn (not replaced by another message): memory pass now or when idle.
                if chat.finish(turn_id) {
                    let delay = if outcome.memory_now { Duration::ZERO } else { crate::MEMORY_IDLE };
                    crate::schedule_memory_pass(&app, delay);
                }
                return;
            }
            Err(e) => emit(ChatEvent::Error { kind: e.kind, message: e.message }),
        }
        chat.finish(turn_id);
    });
    Ok(())
}

/// The confirm bubble's answer for a tool call ("yes" | "always" | "no"). False if the question is no longer
/// open (the turn was cancelled or timed out).
#[tauri::command]
pub fn tool_confirm(state: State<'_, AppState>, call_id: String, answer: Answer) -> bool {
    state.chat.toolbox().answer(&call_id, answer)
}

#[tauri::command]
pub fn chat_cancel(state: State<'_, AppState>) {
    state.chat.cancel();
}

#[tauri::command]
pub fn history_list(state: State<'_, AppState>) -> HistoryView {
    state.chat.history_view()
}

/// Deletes the conversation (also from the memory database); facts stay.
#[tauri::command]
pub fn history_clear(app: AppHandle, state: State<'_, AppState>) {
    state.memory_pass.cancel();
    state.chat.clear();
    crate::emit_memory_changed(&app, true);
}

/// "شروع تازه": the conversation so far stays in the panel but is no longer sent to the model; the memory
/// pass folds it into the summary right away.
#[tauri::command]
pub fn history_fresh_start(app: AppHandle, state: State<'_, AppState>) {
    if state.chat.fresh_start() {
        crate::schedule_memory_pass(&app, Duration::ZERO);
    }
}

// ───────────────────────────── memory (phase 4) ─────────────────────────────

/// The memory tab's view.
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MemoryView {
    /// False when the database couldn't be opened (nothing is remembered this session).
    available: bool,
    facts: Vec<Fact>,
    /// Summary of the conversation before the messages still sent word for word (English).
    summary: String,
    /// Stored messages.
    messages: i64,
    /// Unix ms of the last memory pass that wrote something.
    last_pass_at: Option<i64>,
}

fn memory_view(state: &AppState) -> Result<MemoryView, String> {
    let Some(store) = state.chat.store() else {
        return Ok(MemoryView { available: false, facts: Vec::new(), summary: String::new(), messages: 0, last_pass_at: None });
    };
    let err = |e: rusqlite::Error| e.to_string();
    Ok(MemoryView {
        available: true,
        facts: store.facts().map_err(err)?,
        summary: store.summary().map_err(err)?,
        messages: store.message_count().map_err(err)?,
        last_pass_at: store.last_pass_at().map_err(err)?,
    })
}

fn memory_store(state: &AppState) -> Result<&std::sync::Arc<memory::store::Store>, String> {
    state.chat.store().ok_or_else(|| "memory is unavailable".to_string())
}

#[tauri::command]
pub fn memory_get(state: State<'_, AppState>) -> Result<MemoryView, String> {
    memory_view(&state)
}

/// Adds a fact in the user's own words. Errors: "empty", "duplicate".
#[tauri::command]
pub fn memory_fact_add(app: AppHandle, state: State<'_, AppState>, text: String) -> Result<MemoryView, String> {
    let store = memory_store(&state)?;
    let text = memory::user_fact_text(&text).ok_or("empty")?;
    if store.facts().map_err(|e| e.to_string())?.iter().any(|f| same_fact(&f.text, &text)) {
        return Err("duplicate".into());
    }
    store.add_fact(&text, Category::Other, 3, FactSource::User, local_clock().ts_ms).map_err(|e| e.to_string())?;
    crate::emit_memory_changed(&app, false);
    memory_view(&state)
}

/// Rewrites a fact; a memory pass never changes it afterwards. Errors: "empty", "not_found".
#[tauri::command]
pub fn memory_fact_update(app: AppHandle, state: State<'_, AppState>, id: i64, text: String) -> Result<MemoryView, String> {
    let store = memory_store(&state)?;
    let text = memory::user_fact_text(&text).ok_or("empty")?;
    let facts = store.facts().map_err(|e| e.to_string())?;
    let fact = facts.iter().find(|f| f.id == id).ok_or("not_found")?;
    store.update_fact(id, &text, fact.category, fact.importance, FactSource::User, local_clock().ts_ms).map_err(|e| e.to_string())?;
    crate::emit_memory_changed(&app, false);
    memory_view(&state)
}

#[tauri::command]
pub fn memory_fact_delete(app: AppHandle, state: State<'_, AppState>, id: i64) -> Result<MemoryView, String> {
    let store = memory_store(&state)?;
    if !store.delete_fact(id).map_err(|e| e.to_string())? {
        return Err("not_found".into());
    }
    crate::emit_memory_changed(&app, false);
    memory_view(&state)
}

/// "پاک کردن همه‌چیز": the whole conversation, every fact and the summary.
#[tauri::command]
pub fn memory_clear(app: AppHandle, state: State<'_, AppState>) -> Result<MemoryView, String> {
    let store = memory_store(&state)?;
    state.memory_pass.cancel();
    state.chat.clear();
    store.clear_all().map_err(|e| e.to_string())?;
    crate::emit_memory_changed(&app, true);
    memory_view(&state)
}

/// Where the context goes, for the saved settings or (settings window) an unsaved `num_ctx` / persona.
/// Never contacts Ollama.
#[tauri::command]
pub fn chat_budget(state: State<'_, AppState>, num_ctx: Option<u32>, persona: Option<PersonaSettings>) -> Budget {
    let conf = state.chat_config();
    let ai = match num_ctx {
        Some(n) => AiSettings { num_ctx: n, ..conf.ai }.sanitized(),
        None => conf.ai,
    };
    let persona = persona.map(PersonaSettings::sanitized).unwrap_or(conf.persona);
    state.chat.budget(&ai, &persona, &conf.tools, local_clock().local)
}

/// Aura's mood right now (changes are also pushed as `aura://mood`).
#[tauri::command]
pub fn mood_get(state: State<'_, AppState>) -> Mood {
    let clock = local_clock();
    state.chat.mood(clock.local, clock.ts_ms)
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AiStatus {
    reachable: bool,
    version: Option<String>,
    base_url: String,
    /// Configured model ("" = not chosen yet; picked on the first message).
    model: String,
    error: Option<AiError>,
}

async fn check_status(cfg: &AiSettings) -> AiStatus {
    let base_url = normalize_base_url(&cfg.base_url);
    let result = match provider_for(cfg) {
        Ok(p) => p.health().await,
        Err(e) => Err(e),
    };
    match result {
        Ok(info) => AiStatus { reachable: true, version: Some(info.version), base_url, model: cfg.model.clone(), error: None },
        Err(e) => AiStatus { reachable: false, version: None, base_url, model: cfg.model.clone(), error: Some(e) },
    }
}

/// Stores the status of the saved settings and tells every window if it changed (the error text alone
/// doesn't count, so a flaky message can't spam events).
fn publish_status(app: &AppHandle, status: &AiStatus) {
    let state = app.state::<AppState>();
    let changed = match state.ai_status.lock() {
        Ok(mut last) => {
            let same = last.as_ref().is_some_and(|l| {
                (l.reachable, &l.version, &l.base_url, &l.model) == (status.reachable, &status.version, &status.base_url, &status.model)
            });
            *last = Some(status.clone());
            !same
        }
        Err(_) => false,
    };
    if changed {
        log_err("ai status event", app.emit(events::EVENT_AI_STATUS, status.clone()));
    }
}

/// Health check (`/api/version`). Never fails: an unreachable server is a normal status. With `base_url` it
/// checks that address instead of the saved one (and doesn't publish the result).
#[tauri::command]
pub async fn ai_status(app: AppHandle, state: State<'_, AppState>, base_url: Option<String>) -> Result<AiStatus, String> {
    let is_saved = base_url.as_deref().is_none_or(|u| u.trim().is_empty());
    let status = check_status(&ai_settings_for(&state, base_url)).await;
    if is_saved {
        publish_status(&app, &status);
    }
    Ok(status)
}

#[tauri::command]
pub async fn ai_models(state: State<'_, AppState>, base_url: Option<String>) -> Result<Vec<ModelInfo>, AiError> {
    let cfg = ai_settings_for(&state, base_url);
    provider_for(&cfg)?.list_models().await
}

#[tauri::command]
pub async fn ai_model_caps(state: State<'_, AppState>, model: String, base_url: Option<String>) -> Result<ModelCaps, AiError> {
    let model = clean_model_name(&model)?;
    let cfg = ai_settings_for(&state, base_url);
    provider_for(&cfg)?.model_caps(&model).await
}

/// Events of a model download.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(tag = "type", rename_all = "snake_case", rename_all_fields = "camelCase")]
pub enum PullEvent {
    Progress(PullProgress),
    Done { model: String },
    Error { kind: ErrorKind, message: String },
}

/// Progress updates more often than this are dropped (Ollama sends many per second); phase changes and
/// the final line always go through.
const PULL_PROGRESS_INTERVAL: Duration = Duration::from_millis(150);

/// Downloads a model (`/api/pull`). Events end with exactly one `done` or `error`; starting another download
/// cancels the running one.
#[tauri::command]
pub fn ai_pull_model(
    app: AppHandle,
    state: State<'_, AppState>,
    model: String,
    base_url: Option<String>,
    on_event: Channel<PullEvent>,
) -> Result<(), AiError> {
    let model = clean_model_name(&model)?;
    let cfg = ai_settings_for(&state, base_url);
    let provider = provider_for(&cfg)?;
    let chat = state.chat.clone();
    let (id, token) = state.pull.begin();
    tauri::async_runtime::spawn(async move {
        let send = |ev: PullEvent| {
            if let Err(e) = on_event.send(ev) {
                eprintln!("[aura] pull: channel send failed: {e}");
            }
        };
        let mut last: Option<(PullPhase, Instant)> = None;
        let result = provider
            .pull(&model, &token, &mut |p| {
                let now = Instant::now();
                let due = match last {
                    Some((phase, at)) => phase != p.phase || now.duration_since(at) >= PULL_PROGRESS_INTERVAL,
                    None => true,
                };
                if due || p.phase == PullPhase::Success {
                    last = Some((p.phase, now));
                    send(PullEvent::Progress(p));
                }
            })
            .await;
        match result {
            Ok(()) => {
                eprintln!("[aura] pull: {model} installed");
                chat.forget_all_caps();
                send(PullEvent::Done { model });
            }
            Err(e) => send(PullEvent::Error { kind: e.kind, message: e.message }),
        }
        app.state::<AppState>().pull.finish(id);
    });
    Ok(())
}

#[tauri::command]
pub fn ai_pull_cancel(state: State<'_, AppState>) {
    state.pull.cancel();
}

/// Personality test with the saved settings (docs/AI_PROVIDERS.md). Events end with exactly one `done` or
/// `error`; nothing is added to the conversation.
#[tauri::command]
pub fn ai_test_model(app: AppHandle, state: State<'_, AppState>, on_event: Channel<ProbeEvent>) -> Result<(), AiError> {
    let conf = state.chat_config();
    let provider = provider_for(&conf.ai)?;
    let chat = state.chat.clone();
    let (id, token) = state.probe.begin();
    tauri::async_runtime::spawn(async move {
        let emit = move |ev: ProbeEvent| {
            if let Err(e) = on_event.send(ev) {
                eprintln!("[aura] probe: channel send failed: {e}");
            }
        };
        if let Some(model) = crate::probe::run(&chat, &provider, &conf.ai, &conf.persona, local_clock().local, token, &emit).await {
            crate::remember_model(&app, model);
        }
        app.state::<AppState>().probe.finish(id);
    });
    Ok(())
}

#[tauri::command]
pub fn ai_test_cancel(state: State<'_, AppState>) {
    state.probe.cancel();
}

// ───────────────────────────── settings window ─────────────────────────────

#[tauri::command]
pub fn settings_get(state: State<'_, AppState>) -> Settings {
    state.settings_snapshot()
}

/// Applies a patch from the settings window and returns the saved (sanitized) settings.
#[tauri::command]
pub fn settings_set(app: AppHandle, state: State<'_, AppState>, patch: SettingsPatch) -> Result<Settings, String> {
    let changes = state.update_settings(|s| s.apply(patch)).ok_or("settings are unavailable")?;
    let saved = state.settings_snapshot();
    if !changes.any {
        return Ok(saved);
    }
    crate::emit_settings(&app);
    if changes.connection {
        let cfg = saved.ai.clone();
        let app2 = app.clone();
        tauri::async_runtime::spawn(async move {
            let status = check_status(&cfg).await;
            publish_status(&app2, &status);
        });
    }
    if changes.first_run_completed {
        // Aura shows herself and says her first hello.
        crate::show_aura(&app);
        log_err("first hello event", app.emit_to(MAIN_WINDOW, events::EVENT_FIRST_HELLO, ()));
    }
    Ok(saved)
}

#[tauri::command]
pub async fn settings_open(app: AppHandle, tab: Option<String>) {
    let tab = tab.filter(|t| matches!(t.as_str(), "ai" | "persona" | "memory"));
    crate::open_settings_at(&app, tab);
}

/// The tab the settings window was opened for (once).
#[tauri::command]
pub fn settings_pending_tab(state: State<'_, AppState>) -> Option<String> {
    state.settings_tab.lock().ok().and_then(|mut t| t.take())
}

/// Opens one of a few fixed web pages in the default browser (never an arbitrary URL from the webview).
#[tauri::command]
pub fn open_external(target: String) -> Result<(), String> {
    let url = match target.as_str() {
        "ollama_download" => "https://ollama.com/download",
        "ollama_models" => "https://ollama.com/search",
        _ => return Err(format!("unknown link: {target}")),
    };
    tauri_plugin_opener::open_url(url, None::<&str>).map_err(|e| e.to_string())
}
