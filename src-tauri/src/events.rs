//! Events sent to the frontend. Keep in sync with `EVENTS` in src/lib/ipc/index.ts.

use serde::Serialize;

pub const EVENT_CURSOR: &str = "aura://cursor";
pub const EVENT_SCALE: &str = "aura://scale";
pub const EVENT_VISIBILITY: &str = "aura://visibility";
/// Open the chat box (global shortcut / tray). No payload.
pub const EVENT_OPEN_CHAT: &str = "aura://open-chat";
/// Settings were changed (settings window, auto-picked model). Payload: the whole `Settings`. To all windows.
pub const EVENT_SETTINGS_CHANGED: &str = "aura://settings-changed";
/// The Ollama status changed (reachable, version, address or model). Payload: `AiStatus`. To all windows.
pub const EVENT_AI_STATUS: &str = "aura://ai-status";
/// First-run setup finished: Aura says her first hello (wave). Main window only. No payload.
pub const EVENT_FIRST_HELLO: &str = "aura://first-hello";
/// Aura's mood changed (a reply's feeling, fading after ~10 min, sleepy at night). Payload: "neutral" |
/// "happy" | "sad" | "annoyed" | "sleepy". Main window only.
pub const EVENT_MOOD: &str = "aura://mood";
/// A memory pass learned (or corrected) facts: the main window shows "یادم موند ✓". Payload:
/// `MemoryLearned`. Main window only.
pub const EVENT_MEMORY_LEARNED: &str = "aura://memory-learned";
/// Facts, summary or the stored conversation changed (a pass, an edit, "delete everything"). Payload:
/// `MemoryChanged`. To all windows.
pub const EVENT_MEMORY_CHANGED: &str = "aura://memory-changed";
/// Switch the open settings window to a tab (e.g. "memory" from the hint). Payload: the tab id.
pub const EVENT_SETTINGS_TAB: &str = "aura://settings-tab";
/// A reminder is due (phase 5): Aura (shown first if hidden) waves, says it in the bubble, a "ding" plays.
/// Payload: `ReminderDue`. Main window only.
pub const EVENT_REMINDER: &str = "aura://reminder";

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ReminderDue {
    pub id: i64,
    /// What to remind, as the model wrote it.
    pub text: String,
    /// The bubble's line ("⏰ یادت نره: …"), also stored in the conversation.
    pub message: String,
    /// Unix ms.
    pub due_at: i64,
    /// Fired well after its time (the app wasn't running).
    pub late: bool,
}

#[derive(Debug, Clone, Serialize)]
pub struct MemoryLearned {
    /// The facts as stored (English).
    pub facts: Vec<String>,
}

#[derive(Debug, Clone, Copy, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MemoryChanged {
    /// The conversation itself was deleted: the main window empties its history.
    pub conversation_cleared: bool,
}

#[derive(Debug, Clone, Copy, Serialize)]
pub struct CursorPayload {
    pub x: f64,
    pub y: f64,
    pub inside: bool,
}
