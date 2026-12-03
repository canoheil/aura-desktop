//! Events sent to the frontend. Keep in sync with `EVENTS` in src/lib/ipc/index.ts.

use serde::Serialize;

pub const EVENT_CURSOR: &str = "aura://cursor";
pub const EVENT_SCALE: &str = "aura://scale";
pub const EVENT_VISIBILITY: &str = "aura://visibility";
/// Open the chat box (global shortcut / tray). No payload.
pub const EVENT_OPEN_CHAT: &str = "aura://open-chat";

#[derive(Debug, Clone, Copy, Serialize)]
pub struct CursorPayload {
    pub x: f64,
    pub y: f64,
    pub inside: bool,
}
