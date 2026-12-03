//! IPC commands called from src/lib/ipc/index.ts.

use crate::ai::{
    ollama::{normalize_base_url, OllamaProvider},
    types::{AiError, ChatEvent, ErrorKind, ModelCaps, ModelInfo},
    ChatProvider,
};
use crate::chat::{Clock, HistoryEntry};
use crate::{AppState, MAIN_WINDOW};
use serde::Serialize;
use std::time::Duration;
use tauri::{ipc::Channel, AppHandle, Manager, State, WebviewWindow};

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

/// First frame is on screen → reveal the window (it starts hidden to avoid an empty/white flash).
#[tauri::command]
pub fn frontend_ready(window: WebviewWindow, state: State<'_, AppState>) -> Result<(), String> {
    if window.label() != MAIN_WINDOW {
        return Ok(());
    }
    crate::reveal_once(&window, &state).map_err(|e| e.to_string())
}

#[tauri::command]
pub fn set_click_through(window: WebviewWindow, ignore: bool) -> Result<(), String> {
    window.set_ignore_cursor_events(ignore).map_err(|e| e.to_string())
}

// ───────────────────────────── chat & AI (phase 2) ─────────────────────────────

fn provider_for(cfg: &crate::settings::AiSettings) -> Result<OllamaProvider, AiError> {
    OllamaProvider::new(&cfg.base_url, Duration::from_secs(cfg.timeout_secs.into()))
}

/// Starts a reply; events stream over `on_event` and always end with one `done` or `error`. A running reply
/// is cancelled first.
#[tauri::command]
pub fn chat_send(app: AppHandle, state: State<'_, AppState>, text: String, on_event: Channel<ChatEvent>) -> Result<(), String> {
    if text.trim().is_empty() {
        return Err("empty message".into());
    }
    let cfg = state.ai_settings();
    let chat = state.chat.clone();
    let (turn_id, token) = chat.begin();
    tauri::async_runtime::spawn(async move {
        let emit = move |ev: ChatEvent| {
            if let Err(e) = on_event.send(ev) {
                eprintln!("[aura] chat: channel send failed: {e}");
            }
        };
        match provider_for(&cfg) {
            Ok(provider) => {
                let now = chrono::Local::now();
                let clock = Clock { local: now.naive_local(), ts_ms: now.timestamp_millis() };
                let outcome = chat.run_turn(&provider, &cfg, &text, clock, token, &emit).await;
                if let Some(model) = outcome.resolved_model {
                    eprintln!("[aura] chat: using model {model}");
                    app.state::<AppState>().update_settings(|s| {
                        if s.ai.model.is_empty() {
                            s.ai.model = model;
                        }
                    });
                }
            }
            Err(e) => emit(ChatEvent::Error { kind: e.kind, message: e.message }),
        }
        chat.finish(turn_id);
    });
    Ok(())
}

#[tauri::command]
pub fn chat_cancel(state: State<'_, AppState>) {
    state.chat.cancel();
}

#[tauri::command]
pub fn history_list(state: State<'_, AppState>) -> Vec<HistoryEntry> {
    state.chat.history()
}

#[tauri::command]
pub fn history_clear(state: State<'_, AppState>) {
    state.chat.clear();
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AiStatus {
    reachable: bool,
    version: Option<String>,
    base_url: String,
    /// Configured model ("" = not chosen yet; picked on the first message).
    model: String,
    error: Option<AiError>,
}

/// Health check (`/api/version`). Never fails: an unreachable server is a normal status.
#[tauri::command]
pub async fn ai_status(state: State<'_, AppState>) -> Result<AiStatus, String> {
    let cfg = state.ai_settings();
    let base_url = normalize_base_url(&cfg.base_url);
    let result = match provider_for(&cfg) {
        Ok(p) => p.health().await,
        Err(e) => Err(e),
    };
    Ok(match result {
        Ok(info) => AiStatus { reachable: true, version: Some(info.version), base_url, model: cfg.model, error: None },
        Err(e) => AiStatus { reachable: false, version: None, base_url, model: cfg.model, error: Some(e) },
    })
}

#[tauri::command]
pub async fn ai_models(state: State<'_, AppState>) -> Result<Vec<ModelInfo>, AiError> {
    let cfg = state.ai_settings();
    provider_for(&cfg)?.list_models().await
}

#[tauri::command]
pub async fn ai_model_caps(state: State<'_, AppState>, model: String) -> Result<ModelCaps, AiError> {
    let model = model.trim().to_string();
    if model.is_empty() {
        return Err(AiError::new(ErrorKind::ModelMissing, "no model given"));
    }
    let cfg = state.ai_settings();
    provider_for(&cfg)?.model_caps(&model).await
}
