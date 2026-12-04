//! Tools (phase 5, docs/ARCHITECTURE.md "Tool Calling"): things Aura can do when the user asks — set a
//! reminder, remember or forget a fact, look at the PC's status.
//!
//! - `ToolSpec`: name, JSON schema (sent as Ollama `tools`) and default permission of every tool.
//! - `offered`: which tools a request carries — every allowed one with a standard context, only the ones the
//!   keyword router (`router`) matched in compact mode (each schema costs prompt tokens).
//! - `Toolbox`: runs a call and keeps what the tools need between calls (database, CPU sampler) plus the
//!   open "may I?" questions of the confirm bubble.
//!
//! The loop itself (model → tool calls → results → model, at most `MAX_ROUNDS`) is in `chat::run_turn`,
//! next to the streaming it is part of. Tools only work with models whose `/api/show` capabilities include
//! `tools`; for others chat works as before.
//!
//! Independent of Tauri (like `chat`): what the app has to do after a tool ran (refresh the memory tab, …)
//! follows from the `ChatEvent::ToolDone` the turn emits.

pub mod memory_tool;
pub mod reminder;
pub mod router;
pub mod system_info;

use crate::ai::types::ToolCall;
use crate::chat::Clock;
use crate::memory::store::Store;
use crate::settings::{Permission, ToolSettings};
use serde::Deserialize;
use serde_json::{json, Value};
use std::{
    collections::HashMap,
    sync::{Arc, Mutex},
    time::Duration,
};
use tokio::sync::oneshot;
use tokio_util::sync::CancellationToken;

/// Model requests with tools per turn; the request after the last one carries no tools, so the model has
/// to answer in words.
pub const MAX_ROUNDS: usize = 5;
/// Calls run per round (more in one message are answered with an error).
pub const MAX_CALLS_PER_ROUND: usize = 4;
/// A tool result is cut to this many chars before it goes to the model (docs/ARCHITECTURE.md, "حالت‌ها").
pub const RESULT_CHARS_COMPACT: usize = 300;
pub const RESULT_CHARS_STANDARD: usize = 1000;
/// An unanswered confirm bubble counts as "no" after this.
pub const CONFIRM_TIMEOUT: Duration = Duration::from_secs(120);

pub const REMINDER: &str = "reminder";
pub const MEMORY: &str = "memory";
pub const SYSTEM_INFO: &str = "system_info";

pub struct ToolSpec {
    pub name: &'static str,
    /// Permission when the user hasn't chosen one.
    pub default: Permission,
    schema: fn() -> Value,
}

impl ToolSpec {
    /// The Ollama `tools[]` entry.
    pub fn schema(&self) -> Value {
        (self.schema)()
    }
}

/// Every tool, in the order they are offered.
pub static SPECS: [ToolSpec; 3] = [
    ToolSpec { name: REMINDER, default: Permission::Auto, schema: reminder::schema },
    ToolSpec { name: MEMORY, default: Permission::Auto, schema: memory_tool::schema },
    ToolSpec { name: SYSTEM_INFO, default: Permission::Auto, schema: system_info::schema },
];

pub fn spec(name: &str) -> Option<&'static ToolSpec> {
    SPECS.iter().find(|s| s.name == name)
}

/// The user's choice for `name`, else the tool's default (unknown tools: blocked).
pub fn permission(settings: &ToolSettings, name: &str) -> Permission {
    match settings.permissions.get(name) {
        Some(p) => *p,
        None => spec(name).map_or(Permission::Blocked, |s| s.default),
    }
}

/// Tools that may be offered at all (not blocked).
pub fn allowed(settings: &ToolSettings) -> Vec<&'static ToolSpec> {
    SPECS.iter().filter(|s| permission(settings, s.name) != Permission::Blocked).collect()
}

/// The tools for this message: all allowed ones (standard context: the schemas stay the same every turn,
/// so the KV cache holds), or in compact mode only those the router matched in `text`.
pub fn offered(settings: &ToolSettings, text: &str, compact: bool) -> Vec<&'static ToolSpec> {
    let allowed = allowed(settings);
    if !compact {
        return allowed;
    }
    let routed = router::route(text);
    allowed.into_iter().filter(|s| routed.contains(&s.name)).collect()
}

/// The Ollama `tools` array.
pub fn schemas(specs: &[&ToolSpec]) -> Value {
    Value::Array(specs.iter().map(|s| s.schema()).collect())
}

/// What a tool sees of the turn.
#[derive(Debug, Clone, Copy)]
pub struct ToolCtx {
    pub clock: Clock,
    pub compact: bool,
}

/// A tool's result: `content` goes to the model, `info` to the UI (e.g. a reminder's time for the chip).
#[derive(Debug, Clone, PartialEq)]
pub struct ToolOutput {
    pub ok: bool,
    pub content: String,
    pub info: Value,
}

impl ToolOutput {
    pub fn ok(content: Value, info: Value) -> Self {
        Self { ok: true, content: content.to_string(), info }
    }

    /// A failure the model should know about (it can fix its arguments or tell the user).
    pub fn err(message: impl Into<String>) -> Self {
        let message = message.into();
        Self { ok: false, content: json!({ "ok": false, "error": message }).to_string(), info: json!({ "error": message }) }
    }

    /// A failure with extra data for the model (e.g. the closest matches).
    pub fn err_with(message: impl Into<String>, extra: Value) -> Self {
        let message = message.into();
        let mut content = json!({ "ok": false, "error": message });
        if let (Some(c), Value::Object(e)) = (content.as_object_mut(), extra) {
            c.extend(e);
        }
        Self { ok: false, content: content.to_string(), info: json!({ "error": message }) }
    }
}

/// Cuts a result for the model (chars, not bytes; never inside a UTF-8 sequence).
pub fn cap_result(content: &str, compact: bool) -> String {
    let max = if compact { RESULT_CHARS_COMPACT } else { RESULT_CHARS_STANDARD };
    if content.chars().count() <= max {
        return content.to_string();
    }
    let mut out: String = content.chars().take(max.saturating_sub(1)).collect();
    out.push('…');
    out
}

/// The user's answer in the confirm bubble.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Answer {
    Yes,
    /// Yes, and don't ask again for this tool (stored as `auto`).
    Always,
    No,
}

#[derive(Default)]
pub struct Toolbox {
    store: Option<Arc<Store>>,
    system: system_info::Sampler,
    /// Open confirm bubbles: call id → where the answer goes.
    confirms: Mutex<HashMap<String, oneshot::Sender<Answer>>>,
}

impl Toolbox {
    pub fn new(store: Option<Arc<Store>>) -> Self {
        Self { store, ..Self::default() }
    }

    /// Runs one call (the permission was checked by the caller).
    pub async fn execute(&self, call: &ToolCall, ctx: &ToolCtx) -> ToolOutput {
        let args = &call.function.arguments;
        match call.function.name.as_str() {
            REMINDER => reminder::run(self.store.as_deref(), args, ctx),
            MEMORY => memory_tool::run(self.store.as_deref(), args, ctx),
            SYSTEM_INFO => self.system.run(ctx).await,
            other => ToolOutput::err(format!("unknown tool `{other}`")),
        }
    }

    /// Opens a confirm question; send the event after this, then `wait`.
    pub fn ask(&self, call_id: &str) -> oneshot::Receiver<Answer> {
        let (tx, rx) = oneshot::channel();
        if let Ok(mut m) = self.confirms.lock() {
            m.insert(call_id.to_string(), tx);
        }
        rx
    }

    /// The user answered (`tool_confirm`). False if the question is no longer open.
    pub fn answer(&self, call_id: &str, answer: Answer) -> bool {
        let tx = self.confirms.lock().ok().and_then(|mut m| m.remove(call_id));
        tx.is_some_and(|tx| tx.send(answer).is_ok())
    }

    /// The answer; "no" when the turn is cancelled or nobody answers within `timeout`.
    pub async fn wait(&self, call_id: &str, rx: oneshot::Receiver<Answer>, cancel: &CancellationToken, timeout: Duration) -> Answer {
        let answer = tokio::select! {
            biased;
            _ = cancel.cancelled() => Answer::No,
            r = tokio::time::timeout(timeout, rx) => match r {
                Ok(Ok(a)) => a,
                _ => Answer::No,
            },
        };
        if let Ok(mut m) = self.confirms.lock() {
            m.remove(call_id);
        }
        answer
    }
}

// ───────────────────────────── argument helpers ─────────────────────────────

/// Persian / Arabic-Indic digits → ASCII ("۲۰" → "20").
pub fn ascii_digits(s: &str) -> String {
    s.chars()
        .map(|c| match c {
            '۰'..='۹' => char::from(b'0' + (c as u32 - '۰' as u32) as u8),
            '٠'..='٩' => char::from(b'0' + (c as u32 - '٠' as u32) as u8),
            '٫' => '.',
            c => c,
        })
        .collect()
}

/// A non-empty string argument (trimmed).
pub fn str_arg(args: &Value, key: &str) -> Option<String> {
    let s = match args.get(key)? {
        Value::String(s) => s.trim().to_string(),
        Value::Number(n) => n.to_string(),
        _ => return None,
    };
    (!s.is_empty()).then_some(s)
}

/// A number argument; small models also send numbers as strings ("20", "۲۰").
pub fn num_arg(args: &Value, key: &str) -> Option<f64> {
    match args.get(key)? {
        Value::Number(n) => n.as_f64(),
        Value::String(s) => ascii_digits(s.trim()).parse().ok(),
        _ => None,
    }
    .filter(|n: &f64| n.is_finite())
}

/// The `action` argument, lowercased.
pub fn action_arg(args: &Value) -> Option<String> {
    str_arg(args, "action").map(|a| a.to_ascii_lowercase())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn permissions_fall_back_to_the_defaults() {
        let mut s = ToolSettings::default();
        assert_eq!(permission(&s, REMINDER), Permission::Auto);
        assert_eq!(permission(&s, "format_disk"), Permission::Blocked, "unknown tools never run");
        s.permissions.insert(MEMORY.into(), Permission::Blocked);
        s.permissions.insert(SYSTEM_INFO.into(), Permission::Confirm);
        assert_eq!(permission(&s, SYSTEM_INFO), Permission::Confirm);
        assert_eq!(allowed(&s).iter().map(|t| t.name).collect::<Vec<_>>(), [REMINDER, SYSTEM_INFO]);
    }

    #[test]
    fn compact_mode_offers_only_routed_tools() {
        let s = ToolSettings::default();
        let names = |v: Vec<&ToolSpec>| v.iter().map(|t| t.name).collect::<Vec<_>>();
        assert_eq!(names(offered(&s, "سلام خوبی؟", false)), [REMINDER, MEMORY, SYSTEM_INFO]);
        assert!(offered(&s, "سلام خوبی؟", true).is_empty());
        assert_eq!(names(offered(&s, "۲۰ دقیقه دیگه یادم بنداز چای رو بردارم", true)), [REMINDER]);
        let blocked = ToolSettings { permissions: [(REMINDER.to_string(), Permission::Blocked)].into() };
        assert!(offered(&blocked, "remind me in 5 minutes", true).is_empty());
    }

    #[test]
    fn every_schema_is_an_ollama_function() {
        for s in &SPECS {
            let v = s.schema();
            assert_eq!(v["type"], "function");
            assert_eq!(v["function"]["name"], s.name);
            assert!(v["function"]["description"].as_str().is_some_and(|d| !d.is_empty()));
            assert_eq!(v["function"]["parameters"]["type"], "object");
        }
        assert_eq!(schemas(&allowed(&ToolSettings::default())).as_array().map(Vec::len), Some(SPECS.len()));
    }

    #[test]
    fn results_are_capped_by_chars() {
        let long = "آ".repeat(2000);
        assert_eq!(cap_result(&long, true).chars().count(), RESULT_CHARS_COMPACT);
        assert_eq!(cap_result(&long, false).chars().count(), RESULT_CHARS_STANDARD);
        assert_eq!(cap_result("ok", true), "ok");
    }

    #[test]
    fn arguments_are_read_leniently() {
        let args = json!({"a": " ۲۰ ", "b": 1.5, "c": "", "d": "x", "e": "abc", "action": "Add"});
        assert_eq!(num_arg(&args, "a"), Some(20.0));
        assert_eq!(num_arg(&args, "b"), Some(1.5));
        assert_eq!(num_arg(&args, "e"), None);
        assert_eq!(str_arg(&args, "c"), None);
        assert_eq!(str_arg(&args, "b").as_deref(), Some("1.5"));
        assert_eq!(action_arg(&args).as_deref(), Some("add"));
        assert_eq!(ascii_digits("۱۴:۳۰ و ٣"), "14:30 و 3");
        let e = ToolOutput::err_with("no match", json!({"closest": ["a"]}));
        assert_eq!(serde_json::from_str::<Value>(&e.content).unwrap(), json!({"ok": false, "error": "no match", "closest": ["a"]}));
    }

    #[tokio::test]
    async fn confirm_questions_are_answered_once_or_time_out() {
        let tb = Toolbox::default();
        let cancel = CancellationToken::new();
        let rx = tb.ask("t1");
        assert!(tb.answer("t1", Answer::Always));
        assert!(!tb.answer("t1", Answer::Yes), "already answered");
        assert_eq!(tb.wait("t1", rx, &cancel, Duration::from_secs(5)).await, Answer::Always);
        let rx = tb.ask("t2");
        assert_eq!(tb.wait("t2", rx, &cancel, Duration::from_millis(20)).await, Answer::No, "timeout");
        assert!(!tb.answer("t2", Answer::Yes), "closed after the timeout");
        let rx = tb.ask("t3");
        cancel.cancel();
        assert_eq!(tb.wait("t3", rx, &cancel, Duration::from_secs(5)).await, Answer::No, "cancelled turn");
    }
}
