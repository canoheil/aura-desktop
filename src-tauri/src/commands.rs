//! IPC commands called from src/lib/ipc/index.ts.

use crate::{AppState, MAIN_WINDOW};
use serde::Serialize;
use tauri::{State, WebviewWindow};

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
