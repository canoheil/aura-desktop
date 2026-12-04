//! Provider-neutral chat types shared by the AI layer, the chat service and the IPC boundary.
//! The serialized shapes of `ChatEvent`, `ModelInfo`, `ModelCaps`, `AiStatus` and `PullProgress` are
//! mirrored in src/lib/ipc/chat.ts and src/lib/ipc/settings.ts — keep them in sync.

use serde::{Deserialize, Serialize};
use std::fmt;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Role {
    System,
    User,
    Assistant,
    /// A tool's result (phase 5). Only inside one turn's requests, never in the stored history.
    Tool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Message {
    pub role: Role,
    pub content: String,
    /// Assistant: the tools the model called in this message (Ollama `tool_calls`).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub tool_calls: Vec<ToolCall>,
    /// Tool: which tool this result is from (Ollama `tool_name`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tool_name: Option<String>,
    /// Tool: the id of the call it answers, when the model gave one (Ollama `tool_call_id`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tool_call_id: Option<String>,
}

impl Message {
    pub fn new(role: Role, content: impl Into<String>) -> Self {
        Self { role, content: content.into(), tool_calls: Vec::new(), tool_name: None, tool_call_id: None }
    }

    /// The model's message that called tools (sent back with the results in the next round).
    pub fn tool_calls(content: impl Into<String>, calls: Vec<ToolCall>) -> Self {
        Self { tool_calls: calls, ..Self::new(Role::Assistant, content) }
    }

    /// A tool's result for the model.
    pub fn tool_result(call: &ToolCall, content: impl Into<String>) -> Self {
        Self { tool_name: Some(call.function.name.clone()), tool_call_id: call.id.clone(), ..Self::new(Role::Tool, content) }
    }
}

/// One tool call from the model (Ollama `message.tool_calls[]`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ToolCall {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub id: Option<String>,
    pub function: ToolFunction,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ToolFunction {
    pub name: String,
    /// A JSON object (models that send a string or nothing are normalized by the stream parser).
    #[serde(default)]
    pub arguments: serde_json::Value,
}

#[cfg(test)]
impl ToolCall {
    pub fn new(name: impl Into<String>, arguments: serde_json::Value) -> Self {
        Self { id: None, function: ToolFunction { name: name.into(), arguments } }
    }
}

/// Generation parameters for one request.
#[derive(Debug, Clone, PartialEq)]
pub struct GenOptions {
    pub num_ctx: u32,
    pub temperature: f32,
    /// Hard token cap for the reply (the soft stop at a sentence end usually ends it earlier).
    pub num_predict: u32,
    pub keep_alive: String,
    pub think: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub struct ChatRequest {
    pub model: String,
    pub messages: Vec<Message>,
    pub options: GenOptions,
    /// Structured output: a JSON schema the reply must follow (Ollama `format`). `None` for chat replies;
    /// the memory pass uses it.
    pub format: Option<serde_json::Value>,
    /// Tool schemas offered to the model (Ollama `tools`, an array); `None` = no tools.
    pub tools: Option<serde_json::Value>,
}

/// One decoded piece of a streamed reply, handed to the caller as it arrives.
#[derive(Debug, Clone, PartialEq)]
pub enum Piece {
    /// The model is reasoning (`message.thinking`). Never shown, only used for the "thinking" animation.
    Thinking,
    Content(String),
    /// The model called tools (Ollama sends them whole, usually at the end of the message).
    ToolCalls(Vec<ToolCall>),
}

/// Returned by the piece callback: keep reading, or close the connection now (soft stop).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Flow {
    Continue,
    Stop,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Usage {
    /// `prompt_eval_count`: prompt tokens (newer Ollama: including the reused KV-cache prefix).
    pub prompt: u32,
    pub completion: u32,
    /// `prompt_eval_cached_count`: prompt tokens reused from the KV cache (missing on older Ollama).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cached: Option<u32>,
}

/// Why a reply ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum EndReason {
    /// The model finished on its own.
    Stop,
    /// Hit `num_predict` (Ollama `done_reason: "length"`): the UI appends "…".
    Length,
    /// We closed the stream at a sentence end because the reply got long enough.
    SoftStop,
    /// The stream ended without a final `done` object (Ollama crashed / connection dropped).
    Incomplete,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct StreamEnd {
    pub reason: EndReason,
    pub usage: Option<Usage>,
}

/// Error categories the UI reacts to differently (docs/AI_PROVIDERS.md, error table).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ErrorKind {
    /// Ollama isn't running / wrong address.
    Unreachable,
    /// The model isn't installed (404), or no model is installed at all.
    ModelMissing,
    /// The prompt didn't fit `num_ctx` (only surfaces if the automatic retry also failed).
    TooLong,
    /// The user's message alone is more than half the room for the conversation: not sent at all.
    InputTooLong,
    /// No data for `timeout_secs`.
    Timeout,
    /// Any other server-side failure (500, out of memory, bad response...).
    Provider,
    Cancelled,
}

/// Also the error payload of the `ai_*` commands (`{ kind, message }`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct AiError {
    pub kind: ErrorKind,
    pub message: String,
}

impl AiError {
    pub fn new(kind: ErrorKind, message: impl Into<String>) -> Self {
        Self { kind, message: message.into() }
    }
}

impl fmt::Display for AiError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{:?}: {}", self.kind, self.message)
    }
}

impl std::error::Error for AiError {}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ProviderInfo {
    pub version: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ModelInfo {
    pub name: String,
    /// Bytes on disk.
    pub size: u64,
    pub family: Option<String>,
    pub parameter_size: Option<String>,
    pub quantization: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ModelCaps {
    /// e.g. `["completion", "tools", "vision", "thinking"]`.
    pub capabilities: Vec<String>,
    /// Trained context window, if the server reports it.
    pub context_length: Option<u32>,
}

/// Streamed to the frontend over a `tauri::ipc::Channel` for one `chat_send`.
/// What a model download (`/api/pull`) is doing right now.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum PullPhase {
    Manifest,
    Downloading,
    Verifying,
    /// Writing the manifest / removing unused layers.
    Writing,
    Success,
    /// A status line we don't know (shown as is).
    Other,
}

/// Download progress, summed over all layers of the model.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PullProgress {
    pub phase: PullPhase,
    /// Ollama's raw status line.
    pub status: String,
    /// Bytes.
    pub completed: u64,
    pub total: u64,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(tag = "type", rename_all = "snake_case", rename_all_fields = "camelCase")]
pub enum ChatEvent {
    Start { message_id: String, model: String },
    /// The model is producing reasoning tokens (not shown).
    Thinking,
    Delta { text: String },
    /// History had to be shortened to fit the context window (shown as a quiet note).
    HistoryTrimmed { dropped: u32 },
    /// A tool needs the user's OK first: the bubble asks (yes / always / no), answered with `tool_confirm`.
    ToolConfirm { call_id: String, tool: String, args: serde_json::Value },
    /// A tool ran, failed or was refused. `info` is for the UI only (e.g. a reminder's time), not the model.
    ToolDone { tool: String, ok: bool, info: serde_json::Value },
    Done { reason: EndReason, usage: Option<Usage> },
    Error { kind: ErrorKind, message: String },
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn chat_events_serialize_as_tagged_camel_case() {
        let ev = ChatEvent::Start { message_id: "m1".into(), model: "gemma4:e2b".into() };
        assert_eq!(serde_json::to_value(ev).unwrap(), json!({"type":"start","messageId":"m1","model":"gemma4:e2b"}));
        assert_eq!(serde_json::to_value(ChatEvent::Thinking).unwrap(), json!({"type":"thinking"}));
        let ev = ChatEvent::Done { reason: EndReason::SoftStop, usage: Some(Usage { prompt: 10, completion: 5, cached: None }) };
        assert_eq!(
            serde_json::to_value(ev).unwrap(),
            json!({"type":"done","reason":"soft_stop","usage":{"prompt":10,"completion":5}})
        );
        let ev = ChatEvent::Error { kind: ErrorKind::ModelMissing, message: "x".into() };
        assert_eq!(serde_json::to_value(ev).unwrap(), json!({"type":"error","kind":"model_missing","message":"x"}));
        let ev = ChatEvent::Done { reason: EndReason::Stop, usage: Some(Usage { prompt: 10, completion: 5, cached: Some(8) }) };
        assert_eq!(serde_json::to_value(ev).unwrap()["usage"], json!({"prompt":10,"completion":5,"cached":8}));
        let ev = ChatEvent::Error { kind: ErrorKind::InputTooLong, message: "x".into() };
        assert_eq!(serde_json::to_value(ev).unwrap()["kind"], "input_too_long");
        let ev = ChatEvent::HistoryTrimmed { dropped: 4 };
        assert_eq!(serde_json::to_value(ev).unwrap(), json!({"type":"history_trimmed","dropped":4}));
    }

    #[test]
    fn roles_are_lowercase() {
        let m = Message::new(Role::Assistant, "hi");
        assert_eq!(serde_json::to_value(m).unwrap(), json!({"role":"assistant","content":"hi"}));
    }

    #[test]
    fn tool_messages_serialize_like_ollama_expects() {
        let call = ToolCall::new("reminder", json!({"action": "add", "in_minutes": 20}));
        let m = Message::tool_calls("", vec![call.clone()]);
        assert_eq!(
            serde_json::to_value(&m).unwrap(),
            json!({"role":"assistant","content":"","tool_calls":[{"function":{"name":"reminder","arguments":{"action":"add","in_minutes":20}}}]})
        );
        let r = Message::tool_result(&ToolCall { id: Some("c1".into()), ..call }, r#"{"ok":true}"#);
        assert_eq!(serde_json::to_value(r).unwrap(), json!({"role":"tool","content":"{\"ok\":true}","tool_name":"reminder","tool_call_id":"c1"}));
        let ev = ChatEvent::ToolConfirm { call_id: "t1".into(), tool: "read_clipboard".into(), args: json!({}) };
        assert_eq!(serde_json::to_value(ev).unwrap(), json!({"type":"tool_confirm","callId":"t1","tool":"read_clipboard","args":{}}));
        let ev = ChatEvent::ToolDone { tool: "reminder".into(), ok: true, info: json!({"dueAt": 5}) };
        assert_eq!(serde_json::to_value(ev).unwrap(), json!({"type":"tool_done","tool":"reminder","ok":true,"info":{"dueAt":5}}));
    }
}
