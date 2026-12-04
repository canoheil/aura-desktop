//! Chat service: one conversation. With a memory store (phase 4) every message is also written to SQLite
//! and the conversation continues after a restart; the newest `MAX_ENTRIES` are kept in memory for the
//! history panel and the prompt.
//!
//! A turn: store the user message → resolve the model (auto-pick on first use) → read its caps (context
//! length) → build system prompt + as much history as fits the budget + the new message with its turn line
//! (time, mood, maybe "be brief") → stream the reply through the soft-stop limiter → store it, learn the
//! token ratio from Ollama's real prompt count, update the mood. A prompt that still doesn't fit (Ollama
//! refuses because we send `truncate: false`) drops the oldest 40% of the window and retries once.
//!
//! Memory (src/memory): the system prompt carries the `memory` block (facts + summary). Messages that leave
//! the window are marked in the store ("window_after"); the memory pass folds them into the summary. When
//! the window passes 70% of its budget, `compaction_target` tells the pass which oldest 40% to fold early,
//! so the hard 40% drop rarely happens.
//!
//! Budgets (docs/ARCHITECTURE.md, "بودجه Context"): `num_ctx` minus 10% safety margin minus the reply share
//! minus the system prompt is the *room* for history + the new message. A message bigger than half the
//! room is refused before anything is sent (`InputTooLong`).
//!
//! Independent of Tauri: events go to an `emit` callback, the provider is a trait object — so the whole
//! flow is unit-tested with a fake provider below.

use crate::ai::{
    ollama::normalize_base_url,
    stream::{compact_tags, ReplyLimiter, SoftLimit},
    types::*,
    ChatProvider,
};
use crate::memory::{self, store::Store};
use crate::persona::{self, Mood, MoodTracker, ReplyMode};
use crate::settings::{AiSettings, PersonaSettings, ReplyLimits};
use crate::tokens::{estimate_tokens, message_tokens, messages_tokens, scaled, Calibrator};
use chrono::NaiveDateTime;
use serde::Serialize;
use std::{
    collections::{HashMap, VecDeque},
    future::Future,
    sync::{
        atomic::{AtomicU32, AtomicU64, Ordering},
        Arc, Mutex,
    },
};
use tokio_util::sync::CancellationToken;

/// Longer input is cut (the UI also limits the text box).
pub const MAX_INPUT_CHARS: usize = 4000;
/// Entries kept in memory for the history panel.
const MAX_ENTRIES: usize = 400;
/// Share of `num_ctx` kept free for estimation error.
const SAFETY_MARGIN: f32 = 0.10;
/// "(be brief)" is added when this many of the last `BRIEF_WINDOW` chat-mode replies hit the soft stop.
const BRIEF_WINDOW: usize = 3;
const BRIEF_AFTER: usize = 2;
/// Log a warning when Ollama's real prompt count gets this close to `num_ctx`.
const PROMPT_WARN_SHARE: f32 = 0.95;
/// Old Aura replies longer than this (tokens) are shortened when sent back as history.
const OLD_REPLY_TOKENS_COMPACT: usize = 120;
const OLD_REPLY_TOKENS_STANDARD: usize = 300;
/// Never ask for less context than this (if the model allows it).
const MIN_CTX: u32 = 2048;
/// History fill (share of its budget) from which the memory pass compacts the oldest 40% after a reply.
const COMPACT_AT: f32 = 0.7;
/// Compaction only once the window has at least this many entries.
const COMPACT_MIN_ENTRIES: usize = 4;

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct HistoryEntry {
    pub id: String,
    pub role: Role,
    /// Raw text as generated (inline `[[tags]]` included; the UI strips them).
    pub text: String,
    /// Unix ms.
    pub ts: i64,
    /// The reply was cut off (cancelled, connection lost, or hit the token cap).
    pub partial: bool,
}

/// The settings a turn reads (a snapshot taken when the message is sent).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct ChatConfig {
    pub ai: AiSettings,
    pub persona: PersonaSettings,
}

/// Wall clock for one turn (injected for tests).
#[derive(Debug, Clone, Copy)]
pub struct Clock {
    pub local: NaiveDateTime,
    pub ts_ms: i64,
}

#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct TurnOutcome {
    /// The model was picked automatically and should be saved to the settings.
    pub resolved_model: Option<String>,
    /// Run the memory pass right after this reply (compaction due, messages left the window unsummarized,
    /// or the user asked Aura to remember something), not only after the idle delay.
    pub memory_now: bool,
}

/// The history panel's view: every entry, and where the part still sent to the model begins.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct HistoryView {
    pub entries: Vec<HistoryEntry>,
    pub window_start: usize,
}

/// Where the context goes (settings: budget chart; main window: the long-message guard). Tokens, already
/// corrected by the model's calibration ratio.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Budget {
    /// Configured model ("" = picked on the first message).
    pub model: String,
    pub num_ctx: u32,
    /// `num_ctx` < 8192: compact prompt.
    pub compact: bool,
    /// Real / estimated tokens for this model (1.0 until Ollama reported a prompt size).
    pub ratio: f32,
    pub safety: u32,
    /// Reply share in chat mode (`num_predict`).
    pub reply: u32,
    /// System prompt (core + extended + the user's notes).
    pub persona: u32,
    /// The `memory` block (facts + summary).
    pub memory: u32,
    /// Phase 5; always 0 for now.
    pub tools: u32,
    /// The part of the conversation that would be sent now.
    pub history: u32,
    /// What's left for history + the new message.
    pub room: u32,
    /// Time/mood line added to every message.
    pub turn_overhead: u32,
    /// Largest message that is still sent (half the room, turn line included).
    pub input_max: u32,
    /// Ollama's real numbers for the last reply with this model (if it reported them).
    pub last_prompt: Option<u32>,
    pub last_cached: Option<u32>,
}

#[derive(Debug, Clone)]
struct LastUsage {
    key: String,
    prompt: u32,
    cached: Option<u32>,
}

#[derive(Default)]
struct Inner {
    entries: Vec<HistoryEntry>,
    /// Database id of each entry (0 = not stored: no store, or the write failed).
    ids: Vec<i64>,
    /// History budget (raw tokens) and compact flag of the last turn, for `compaction_target`.
    history_budget: Option<(usize, bool)>,
    /// Entries before this index are no longer sent to the model (still shown in the history panel).
    window_start: usize,
    /// Bumped by `clear()`, so a turn that was running during a clear doesn't write into the new history.
    generation: u64,
    /// Did the last chat-mode replies hit the soft stop (newest last, at most `BRIEF_WINDOW`).
    recent_soft_stops: VecDeque<bool>,
    mood: MoodTracker,
}

#[derive(Default)]
pub struct ChatService {
    inner: Mutex<Inner>,
    /// The running turn (id, token). Starting a new turn cancels it.
    current: Mutex<Option<(u64, CancellationToken)>>,
    /// Turns run one at a time, in order.
    turn_lock: tokio::sync::Mutex<()>,
    caps: Mutex<HashMap<String, ModelCaps>>,
    calibration: Calibrator,
    last_usage: Mutex<Option<LastUsage>>,
    seq: AtomicU64,
    /// SQLite memory (None in tests and when the database can't be opened at all).
    store: Option<Arc<Store>>,
    /// Unreadable memory-pass answers in a row (see `memory::run_pass`).
    pub(crate) pass_failures: AtomicU32,
}

/// Prompt budget for one request: `room` = what's left for history + the new message.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Room {
    pub safety: usize,
    pub persona: usize,
    pub room: usize,
}

// ───────────────────────────── pure helpers ─────────────────────────────

/// `system_tokens` raw (unscaled); everything returned is scaled by `ratio`.
pub fn room_for(num_ctx: u32, system_tokens: usize, reply_tokens: u32, ratio: f32) -> Room {
    let usable = (num_ctx as f32 * (1.0 - SAFETY_MARGIN)) as usize;
    let persona = scaled(system_tokens, ratio);
    Room { safety: num_ctx as usize - usable, persona, room: usable.saturating_sub(persona + reply_tokens as usize) }
}

/// Preferred models for < 8 GB VRAM first; then anything Gemma; then any chat model (not an embedder).
pub fn pick_default_model(models: &[ModelInfo]) -> Option<String> {
    const PREFERRED: [&str; 4] = ["gemma4:e2b", "gemma4:e4b", "gemma4:latest", "gemma4"];
    for p in PREFERRED {
        if let Some(m) = models.iter().find(|m| m.name == p) {
            return Some(m.name.clone());
        }
    }
    let usable = |m: &&ModelInfo| !m.name.to_lowercase().contains("embed");
    for prefix in ["gemma4", "gemma3n", "gemma3"] {
        if let Some(m) = models.iter().filter(usable).find(|m| m.name.starts_with(prefix)) {
            return Some(m.name.clone());
        }
    }
    models.iter().find(usable).map(|m| m.name.clone())
}

/// The configured context, limited to what the model was trained for.
pub fn effective_num_ctx(configured: u32, model_max: Option<u32>) -> u32 {
    match model_max {
        Some(max) if max > 0 => configured.min(max).max(MIN_CTX.min(max)),
        _ => configured,
    }
}

/// Thinking is off unless the user turned it on AND the model reports the `thinking` capability: always
/// sent explicitly, because Ollama turns it ON by default for thinking-capable models when `think` is
/// omitted, and answers 400 ("does not support thinking") when it is true for a model without it. A
/// companion's 1-3 sentence replies gain nothing from reasoning, but it costs seconds of latency.
pub fn effective_think(requested: bool, caps: Option<&ModelCaps>) -> bool {
    requested && caps.is_some_and(|c| c.capabilities.iter().any(|x| x == "thinking"))
}

/// Key of the caps cache: the same model name on another server can be a different model.
pub fn caps_key(base_url: &str, model: &str) -> String {
    format!("{}|{model}", normalize_base_url(base_url))
}

/// Generation options for one reply: the context size (configured, capped by the model) and thinking (only
/// if asked for and supported).
pub fn gen_options(cfg: &AiSettings, caps: Option<&ModelCaps>, limits: ReplyLimits) -> GenOptions {
    GenOptions {
        num_ctx: effective_num_ctx(cfg.num_ctx, caps.and_then(|c| c.context_length)),
        temperature: cfg.temperature,
        num_predict: limits.num_predict,
        keep_alive: cfg.keep_alive.clone(),
        think: effective_think(cfg.think, caps),
    }
}

/// The configured model, or (setting empty) the best installed one. The second value is `Some` when the
/// model was picked automatically, so the caller can remember it.
pub async fn resolve_model(provider: &dyn ChatProvider, cfg: &AiSettings) -> Result<(String, Option<String>), AiError> {
    let configured = cfg.model.trim();
    if !configured.is_empty() {
        return Ok((configured.to_string(), None));
    }
    let models = provider.list_models().await?;
    match pick_default_model(&models) {
        Some(m) => Ok((m.clone(), Some(m))),
        None => Err(AiError::new(ErrorKind::ModelMissing, "no models installed")),
    }
}

pub(crate) fn soft_limit(limits: ReplyLimits) -> SoftLimit {
    SoftLimit {
        max_sentences: if limits.soft_sentences == 0 { usize::MAX } else { limits.soft_sentences as usize },
        soft_chars: limits.soft_chars as usize,
    }
}

/// Shortens an old reply to its first sentences within `max_tokens`, adding "…".
pub fn shorten_reply(text: &str, max_tokens: usize) -> String {
    if estimate_tokens(text) <= max_tokens {
        return text.to_string();
    }
    let mut out = String::new();
    let mut sentence = String::new();
    for c in text.chars() {
        sentence.push(c);
        if matches!(c, '.' | '!' | '?' | '؟' | '\n') {
            if estimate_tokens(&out) + estimate_tokens(&sentence) > max_tokens {
                break;
            }
            out.push_str(&sentence);
            sentence.clear();
        }
    }
    if out.trim().is_empty() {
        // One huge sentence: hard cut by chars.
        let budget_chars = max_tokens * 2;
        out = text.chars().take(budget_chars).collect();
    }
    format!("{} …", out.trim_end())
}

/// The store marker for the current window: everything up to this id is no longer sent word for word.
fn window_marker(i: &Inner) -> Option<i64> {
    match i.ids.get(i.window_start) {
        Some(&id) if id > 0 => Some(id - 1),
        Some(_) => None,
        None => i.ids.last().copied().filter(|&id| id > 0),
    }
}

fn to_model_message(e: &HistoryEntry, compact: bool) -> Message {
    match e.role {
        Role::Assistant => {
            let cap = if compact { OLD_REPLY_TOKENS_COMPACT } else { OLD_REPLY_TOKENS_STANDARD };
            Message::new(Role::Assistant, shorten_reply(&compact_tags(&e.text), cap))
        }
        role => Message::new(role, e.text.clone()),
    }
}

/// The history part of the prompt: entries from `window_start` that fit `budget` tokens. When they don't,
/// the window start moves forward in batches of 40% (not one message per turn), so the beginning of the
/// prompt stays identical for several turns and Ollama's KV cache stays valid. Returns the new window
/// start and the messages.
pub fn fit_window(entries: &[HistoryEntry], window_start: usize, budget: usize, compact: bool) -> (usize, Vec<Message>) {
    let mut start = window_start.min(entries.len());
    loop {
        // A window never starts with an Aura reply (its question would be missing).
        while start < entries.len() && entries[start].role == Role::Assistant {
            start += 1;
        }
        let msgs: Vec<Message> = entries[start..].iter().map(|e| to_model_message(e, compact)).collect();
        let total: usize = msgs.iter().map(message_tokens).sum();
        if total <= budget || msgs.is_empty() {
            return (start, msgs);
        }
        let len = entries.len() - start;
        start += (len * 2).div_ceil(5).max(1);
    }
}

pub(crate) fn cancelled() -> AiError {
    AiError::new(ErrorKind::Cancelled, "cancelled")
}

pub(crate) async fn or_cancel<T>(cancel: &CancellationToken, fut: impl Future<Output = Result<T, AiError>>) -> Result<T, AiError> {
    tokio::select! {
        biased;
        _ = cancel.cancelled() => Err(cancelled()),
        r = fut => r,
    }
}

fn error_event(e: &AiError) -> ChatEvent {
    ChatEvent::Error { kind: e.kind, message: e.message.clone() }
}

// ───────────────────────────── service ─────────────────────────────

impl ChatService {
    pub fn new() -> Self {
        Self::default()
    }

    /// With SQLite memory: loads the newest messages, so the conversation continues where it stopped (the
    /// window starts after the store's marker; a reply from the last minutes still sets the mood).
    pub fn with_store(store: Arc<Store>) -> Self {
        let loaded = store.recent_messages(MAX_ENTRIES).unwrap_or_else(|e| {
            eprintln!("[aura] memory: cannot load the conversation: {e}");
            Vec::new()
        });
        let window_after = store.markers().map(|m| m.window_after).unwrap_or(0);
        // Message ids continue after the stored ones (they are unique in the database, and two runs may
        // share a millisecond in tests).
        let seq = store.max_message_id().map(|n| n.max(0) as u64 + 1).unwrap_or(1);
        let svc = Self { store: Some(store), seq: AtomicU64::new(seq), ..Self::default() };
        if let Ok(mut i) = svc.inner.lock() {
            i.window_start = loaded.iter().position(|m| m.id > window_after).unwrap_or(loaded.len());
            if let Some(last) = loaded.iter().rev().find(|m| m.entry.role == Role::Assistant) {
                i.mood.observe_reply(&last.entry.text, last.entry.ts);
            }
            for m in loaded {
                i.ids.push(m.id);
                i.entries.push(m.entry);
            }
        }
        svc
    }

    pub(crate) fn store(&self) -> Option<&Arc<Store>> {
        self.store.as_ref()
    }

    /// Waits until no turn is running and keeps others out (the memory pass).
    pub(crate) async fn lock_turns(&self) -> tokio::sync::MutexGuard<'_, ()> {
        self.turn_lock.lock().await
    }

    pub(crate) fn token_ratio(&self, key: &str) -> f32 {
        self.calibration.ratio(key)
    }

    /// Writes the window start to the store (only ever moves forward there).
    fn persist_window(&self, i: &Inner) {
        if let (Some(store), Some(marker)) = (&self.store, window_marker(i)) {
            if let Err(e) = store.set_window_after(marker) {
                eprintln!("[aura] memory: cannot save the window: {e}");
            }
        }
    }

    /// After a memory pass moved the store's window marker (compaction): move the window here too.
    pub(crate) fn sync_window_from_store(&self) {
        let Some(store) = &self.store else { return };
        let Ok(markers) = store.markers() else { return };
        if let Ok(mut i) = self.inner.lock() {
            let pos = i.ids.iter().position(|&id| id > markers.window_after).unwrap_or(i.ids.len());
            if pos > i.window_start {
                i.window_start = pos;
            }
        }
    }

    /// When the window is at least 70% of the last turn's history budget: the id up to which the memory
    /// pass should fold messages into the summary (the oldest 40%, never splitting a question from its
    /// answer, always keeping the last exchange).
    pub(crate) fn compaction_target(&self) -> Option<i64> {
        let i = self.inner.lock().ok()?;
        let (budget, compact) = i.history_budget?;
        let start = i.window_start.min(i.entries.len());
        let window = &i.entries[start..];
        if window.len() < COMPACT_MIN_ENTRIES || budget == 0 {
            return None;
        }
        let tokens: usize = window.iter().map(|e| message_tokens(&to_model_message(e, compact))).sum();
        if (tokens as f32) < budget as f32 * COMPACT_AT {
            return None;
        }
        let mut cut = start + (window.len() * 2).div_ceil(5).max(1);
        while cut < i.entries.len() && i.entries[cut].role == Role::Assistant {
            cut += 1;
        }
        let cut = cut.min(i.entries.len().saturating_sub(2));
        if cut <= start {
            return None;
        }
        i.ids.get(cut - 1).copied().filter(|&id| id > 0)
    }

    /// The `memory` block for the system prompt (None without a store or with nothing remembered yet).
    fn memory_block(&self, persona_cfg: &PersonaSettings, compact: bool) -> Option<String> {
        let store = self.store.as_ref()?;
        let facts = store.facts().unwrap_or_else(|e| {
            eprintln!("[aura] memory: cannot read facts: {e}");
            Vec::new()
        });
        let summary = store.summary().unwrap_or_default();
        memory::prompt_block(persona_cfg, &facts, &summary, compact)
    }

    /// After a reply: should the memory pass run right away?
    fn memory_due_now(&self, text: &str) -> bool {
        let Some(store) = &self.store else { return false };
        let pending = store.markers().is_ok_and(|m| m.window_after > m.summary_upto);
        pending || memory::asks_to_remember(text) || self.compaction_target().is_some()
    }

    #[cfg(test)]
    pub fn history(&self) -> Vec<HistoryEntry> {
        self.inner.lock().map(|i| i.entries.clone()).unwrap_or_default()
    }

    pub fn history_view(&self) -> HistoryView {
        self.inner
            .lock()
            .map(|i| HistoryView { entries: i.entries.clone(), window_start: i.window_start })
            .unwrap_or(HistoryView { entries: Vec::new(), window_start: 0 })
    }

    /// Deletes the conversation (memory store included; facts stay).
    pub fn clear(&self) {
        self.cancel();
        if let Ok(mut i) = self.inner.lock() {
            if let Some(store) = &self.store {
                if let Err(e) = store.clear_conversation() {
                    eprintln!("[aura] memory: cannot delete the conversation: {e}");
                }
            }
            i.entries.clear();
            i.ids.clear();
            i.history_budget = None;
            i.window_start = 0;
            i.generation += 1;
            i.recent_soft_stops.clear();
            i.mood.reset();
        }
    }

    /// "شروع تازه": nothing so far is sent to the model any more (the history panel keeps showing it); the
    /// memory pass then folds it into the summary. Cancels a running reply. Returns true if the window had
    /// anything in it.
    pub fn fresh_start(&self) -> bool {
        self.cancel();
        let Ok(mut i) = self.inner.lock() else { return false };
        let had = i.window_start < i.entries.len();
        i.window_start = i.entries.len();
        i.generation += 1;
        i.recent_soft_stops.clear();
        self.persist_window(&i);
        had
    }

    /// Aura's mood right now (see `persona::MoodTracker`).
    pub fn mood(&self, local: NaiveDateTime, ts_ms: i64) -> Mood {
        self.inner.lock().map(|i| i.mood.current(local, ts_ms)).unwrap_or(Mood::Neutral)
    }

    fn wants_brief(&self) -> bool {
        self.inner.lock().is_ok_and(|i| i.recent_soft_stops.iter().filter(|&&s| s).count() >= BRIEF_AFTER)
    }

    /// After a finished reply: soft-stop statistics (chat mode only) and the mood.
    fn after_reply(&self, mode: ReplyMode, reason: EndReason, reply: &str, ts_ms: i64) {
        let Ok(mut i) = self.inner.lock() else { return };
        if mode == ReplyMode::Chat {
            i.recent_soft_stops.push_back(reason == EndReason::SoftStop);
            while i.recent_soft_stops.len() > BRIEF_WINDOW {
                i.recent_soft_stops.pop_front();
            }
        }
        i.mood.observe_reply(reply, ts_ms);
    }

    /// Removes the entry `id` if it is still the newest one (a message that was refused before sending).
    fn pop_entry(&self, id: &str, generation: u64) {
        if let Ok(mut i) = self.inner.lock() {
            if i.generation == generation && i.entries.last().is_some_and(|e| e.id == id) {
                i.entries.pop();
                i.ids.pop();
                if let Some(store) = &self.store {
                    if let Err(e) = store.delete_message(id) {
                        eprintln!("[aura] memory: cannot delete a refused message: {e}");
                    }
                }
                let len = i.entries.len();
                i.window_start = i.window_start.min(len);
            }
        }
    }

    /// Learns the token ratio from Ollama's real prompt size and keeps the numbers for the budget chart.
    fn learn_usage(&self, key: &str, req: &ChatRequest, usage: Usage) {
        let estimated = messages_tokens(&req.messages);
        let ratio = self.calibration.observe(key, estimated, usage.prompt, usage.cached);
        let num_ctx = req.options.num_ctx;
        if usage.prompt as f32 > num_ctx as f32 * PROMPT_WARN_SHARE {
            eprintln!("[aura] chat: prompt used {} of {num_ctx} tokens (estimated {estimated}, ratio now {ratio:.2})", usage.prompt);
        }
        // With history in the request, the system prompt should have come from the KV cache.
        if let (Some(cached), true) = (usage.cached, req.messages.len() > 2) {
            let system = req.messages.first().map(message_tokens).unwrap_or(0);
            if (cached as usize) < system / 2 {
                eprintln!("[aura] chat: KV cache miss ({cached} of {} prompt tokens reused)", usage.prompt);
            }
        }
        if let Ok(mut last) = self.last_usage.lock() {
            *last = Some(LastUsage { key: key.to_string(), prompt: usage.prompt, cached: usage.cached });
        }
    }

    /// Cached caps only (never asks the server).
    fn known_caps(&self, key: &str) -> Option<ModelCaps> {
        self.caps.lock().ok().and_then(|m| m.get(key).cloned())
    }

    /// Where the context of the next chat-mode turn would go, for these settings (the settings window passes
    /// its unsaved draft). Never asks the server: uses the caps and calibration learned so far.
    pub fn budget(&self, cfg: &AiSettings, persona_cfg: &PersonaSettings, local: NaiveDateTime) -> Budget {
        let key = caps_key(&cfg.base_url, &cfg.model);
        let caps = if cfg.model.is_empty() { None } else { self.known_caps(&key) };
        let num_ctx = effective_num_ctx(cfg.num_ctx, caps.as_ref().and_then(|c| c.context_length));
        let compact = num_ctx < persona::STANDARD_CTX;
        let ratio = self.calibration.ratio(&key);
        let memory_text = self.memory_block(persona_cfg, compact);
        let base = message_tokens(&Message::new(Role::System, persona::system_prompt(persona_cfg, num_ctx, None)));
        let system = message_tokens(&Message::new(Role::System, persona::system_prompt(persona_cfg, num_ctx, memory_text.as_deref())));
        let reply = cfg.reply.chat.num_predict;
        let r = room_for(num_ctx, system, reply, ratio);
        let turn_overhead = scaled(message_tokens(&Message::new(Role::User, format!("{}\n", persona::turn_line(local, Mood::Neutral, false)))), ratio);
        let history = self
            .inner
            .lock()
            .map(|i| {
                let window = &i.entries[i.window_start.min(i.entries.len())..];
                window.iter().map(|e| message_tokens(&to_model_message(e, compact))).sum::<usize>()
            })
            .unwrap_or(0);
        let last = self.last_usage.lock().ok().and_then(|l| l.clone()).filter(|l| l.key == key);
        let n = |v: usize| u32::try_from(v).unwrap_or(u32::MAX);
        Budget {
            model: cfg.model.clone(),
            num_ctx,
            compact,
            ratio,
            safety: n(r.safety),
            reply,
            persona: n(scaled(base, ratio)),
            // r.persona = the whole system message (memory included), scaled
            memory: n(r.persona.saturating_sub(scaled(base, ratio))),
            tools: 0,
            history: n(scaled(history, ratio)),
            room: n(r.room),
            turn_overhead: n(turn_overhead),
            input_max: n(r.room / 2),
            last_prompt: last.as_ref().map(|l| l.prompt),
            last_cached: last.and_then(|l| l.cached),
        }
    }

    /// Registers a new turn and cancels the running one. Call before spawning `run_turn`.
    pub fn begin(&self) -> (u64, CancellationToken) {
        let id = self.seq.fetch_add(1, Ordering::Relaxed);
        let token = CancellationToken::new();
        if let Ok(mut cur) = self.current.lock() {
            if let Some((_, old)) = cur.replace((id, token.clone())) {
                old.cancel();
            }
        }
        (id, token)
    }

    pub fn cancel(&self) {
        if let Ok(mut cur) = self.current.lock() {
            if let Some((_, t)) = cur.take() {
                t.cancel();
            }
        }
    }

    /// Clears the running turn if it is still `turn_id`. Returns false when a newer turn replaced it.
    pub fn finish(&self, turn_id: u64) -> bool {
        let Ok(mut cur) = self.current.lock() else { return false };
        if cur.as_ref().is_some_and(|(id, _)| *id == turn_id) {
            *cur = None;
            return true;
        }
        false
    }

    fn next_id(&self, prefix: &str, ts_ms: i64) -> String {
        format!("{prefix}{ts_ms:x}-{}", self.seq.fetch_add(1, Ordering::Relaxed))
    }

    /// Appends an entry unless the history was cleared since `generation`. Returns false if dropped.
    fn push(&self, entry: HistoryEntry, generation: u64) -> bool {
        let Ok(mut i) = self.inner.lock() else { return false };
        if i.generation != generation {
            return false;
        }
        let id = match &self.store {
            Some(store) => store.insert_message(&entry).unwrap_or_else(|e| {
                eprintln!("[aura] memory: cannot save a message: {e}");
                0
            }),
            None => 0,
        };
        i.entries.push(entry);
        i.ids.push(id);
        if i.entries.len() > MAX_ENTRIES {
            let excess = i.entries.len() - MAX_ENTRIES;
            let window_affected = i.window_start < excess;
            i.entries.drain(..excess);
            i.ids.drain(..excess);
            i.window_start = i.window_start.saturating_sub(excess);
            if window_affected {
                self.persist_window(&i);
            }
        }
        true
    }

    /// History messages for the model (all entries before the newest one, which is the current user
    /// message), fitted to `budget`. Persists the moved window start; returns how many entries left it.
    fn history_for_model(&self, budget: usize, compact: bool) -> (Vec<Message>, usize) {
        let Ok(mut i) = self.inner.lock() else { return (Vec::new(), 0) };
        let prior = i.entries.len().saturating_sub(1);
        let (start, msgs) = fit_window(&i.entries[..prior], i.window_start, budget, compact);
        let dropped = start.saturating_sub(i.window_start);
        i.window_start = start;
        if dropped > 0 {
            // The hard threshold: these left the window without a summary ("pending summary").
            self.persist_window(&i);
        }
        (msgs, dropped)
    }

    /// After a "prompt too long" error: drop the oldest 40% of the window. Returns how many were dropped.
    fn drop_oldest_batch(&self) -> usize {
        let Ok(mut i) = self.inner.lock() else { return 0 };
        let prior = i.entries.len().saturating_sub(1);
        let len = prior.saturating_sub(i.window_start);
        if len == 0 {
            return 0;
        }
        let n = (len * 2).div_ceil(5).max(1);
        i.window_start += n;
        self.persist_window(&i);
        n
    }

    /// Cached `/api/show` result for `key` (see `caps_key`).
    pub async fn caps_for(&self, provider: &dyn ChatProvider, key: &str, model: &str) -> Result<ModelCaps, AiError> {
        if let Some(c) = self.known_caps(key) {
            return Ok(c);
        }
        let caps = provider.model_caps(model).await?;
        if let Ok(mut m) = self.caps.lock() {
            m.insert(key.to_string(), caps.clone());
        }
        Ok(caps)
    }

    fn forget_caps(&self, key: &str) {
        if let Ok(mut m) = self.caps.lock() {
            m.remove(key);
        }
    }

    /// After a model was downloaded (it may replace one with the same name) or the server changed.
    pub fn forget_all_caps(&self) {
        if let Ok(mut m) = self.caps.lock() {
            m.clear();
        }
    }

    /// Runs one turn to completion. Every outcome (reply, error, cancel) is reported through `emit`;
    /// the stream always ends with exactly one `Done` or `Error`.
    pub async fn run_turn(
        &self,
        provider: &dyn ChatProvider,
        conf: &ChatConfig,
        text: &str,
        clock: Clock,
        cancel: CancellationToken,
        emit: &(dyn Fn(ChatEvent) + Send + Sync),
    ) -> TurnOutcome {
        let (cfg, persona_cfg) = (&conf.ai, &conf.persona);
        let _turn = self.turn_lock.lock().await;
        let mut outcome = TurnOutcome::default();
        let text: String = text.trim().chars().take(MAX_INPUT_CHARS).collect();
        let (generation, prev_ts) = self.inner.lock().map(|i| (i.generation, i.entries.last().map(|e| e.ts))).unwrap_or((0, None));
        let user_id = self.next_id("u", clock.ts_ms);
        let user = HistoryEntry { id: user_id.clone(), role: Role::User, text: text.clone(), ts: clock.ts_ms, partial: false };
        self.push(user, generation);
        if cancel.is_cancelled() {
            emit(error_event(&cancelled()));
            return outcome;
        }

        // ── model ──
        let model = match or_cancel(&cancel, resolve_model(provider, cfg)).await {
            Ok((model, picked)) => {
                outcome.resolved_model = picked;
                model
            }
            Err(e) => {
                emit(error_event(&e));
                return outcome;
            }
        };

        // ── caps → context size ──
        let key = caps_key(&cfg.base_url, &model);
        let caps = match or_cancel(&cancel, self.caps_for(provider, &key, &model)).await {
            Ok(c) => Some(c),
            Err(e) if matches!(e.kind, ErrorKind::Unreachable | ErrorKind::ModelMissing | ErrorKind::Cancelled) => {
                emit(error_event(&e));
                return outcome;
            }
            Err(e) => {
                eprintln!("[aura] chat: no caps for {model} ({e}); using configured num_ctx, no thinking");
                None
            }
        };
        let mode = persona::detect_reply_mode(&text);
        let limits = match mode {
            ReplyMode::Chat => cfg.reply.chat,
            ReplyMode::Detail => cfg.reply.detail,
        };
        let options = gen_options(cfg, caps.as_ref(), limits);
        let num_ctx = options.num_ctx;
        let compact = num_ctx < persona::STANDARD_CTX;
        let ratio = self.calibration.ratio(&key);

        // ── prompt ──
        let mood = self.mood(clock.local, clock.ts_ms);
        let brief = mode == ReplyMode::Chat && self.wants_brief();
        let memory_text = self.memory_block(persona_cfg, compact);
        let system = Message::new(Role::System, persona::system_prompt(persona_cfg, num_ctx, memory_text.as_deref()));
        let mut line = persona::turn_line(clock.local, mood, brief);
        // Back after a long break (e.g. the next day): Aura knows the last messages are old.
        if let Some(gap) = prev_ts.and_then(|t| persona::gap_note(clock.ts_ms - t)) {
            line = format!("{line} {gap}");
        }
        let turn = Message::new(Role::User, format!("{line}\n{text}"));
        let room = room_for(num_ctx, message_tokens(&system), limits.num_predict, ratio).room;
        let turn_cost = scaled(message_tokens(&turn), ratio);
        if turn_cost > room / 2 {
            // Pasted walls of text: refused before anything is sent (the UI warns earlier, this is the guard).
            self.pop_entry(&user_id, generation);
            emit(ChatEvent::Error { kind: ErrorKind::InputTooLong, message: format!("message needs ~{turn_cost} tokens, limit {}", room / 2) });
            return outcome;
        }
        // fit_window counts raw estimates
        let budget = ((room - turn_cost) as f32 / ratio) as usize;
        if let Ok(mut i) = self.inner.lock() {
            i.history_budget = Some((budget, compact));
        }

        let message_id = self.next_id("a", clock.ts_ms);
        emit(ChatEvent::Start { message_id: message_id.clone(), model: model.clone() });

        let mut retried = false;
        loop {
            let (history, dropped) = self.history_for_model(budget, compact);
            if dropped > 0 {
                emit(ChatEvent::HistoryTrimmed { dropped: dropped as u32 });
            }
            let mut messages = Vec::with_capacity(history.len() + 2);
            messages.push(system.clone());
            messages.extend(history);
            messages.push(turn.clone());
            let req = ChatRequest { model: model.clone(), messages, options: options.clone(), format: None };

            let mut reply = String::new();
            let mut limiter = ReplyLimiter::new(soft_limit(limits));
            let mut thinking_sent = false;
            let result = provider
                .chat(&req, &cancel, &mut |piece| match piece {
                    Piece::Thinking => {
                        if !thinking_sent {
                            thinking_sent = true;
                            emit(ChatEvent::Thinking);
                        }
                        Flow::Continue
                    }
                    Piece::Content(t) => match limiter.feed(&t) {
                        Some(cut) => {
                            let kept = &t[..cut];
                            if !kept.is_empty() {
                                reply.push_str(kept);
                                emit(ChatEvent::Delta { text: kept.to_string() });
                            }
                            Flow::Stop
                        }
                        None => {
                            reply.push_str(&t);
                            emit(ChatEvent::Delta { text: t });
                            Flow::Continue
                        }
                    },
                })
                .await;

            let save = |text: String, partial: bool| {
                if !text.trim().is_empty() {
                    let entry = HistoryEntry { id: message_id.clone(), role: Role::Assistant, text, ts: clock.ts_ms, partial };
                    self.push(entry, generation);
                }
            };
            match result {
                Ok(end) => {
                    if let Some(usage) = end.usage {
                        self.learn_usage(&key, &req, usage);
                    }
                    self.after_reply(mode, end.reason, &reply, clock.ts_ms);
                    save(reply, matches!(end.reason, EndReason::Incomplete | EndReason::Length));
                    outcome.memory_now = self.memory_due_now(&text);
                    emit(ChatEvent::Done { reason: end.reason, usage: end.usage });
                }
                Err(e) if e.kind == ErrorKind::TooLong && !retried && reply.is_empty() => {
                    retried = true;
                    let ratio = self.calibration.too_long(&key);
                    eprintln!("[aura] chat: prompt too long for {model}; token ratio now {ratio:.2}");
                    let n = self.drop_oldest_batch();
                    if n > 0 {
                        emit(ChatEvent::HistoryTrimmed { dropped: n as u32 });
                        continue;
                    }
                    emit(error_event(&e));
                }
                Err(e) => {
                    save(reply, true);
                    if e.kind == ErrorKind::ModelMissing {
                        self.forget_caps(&key);
                    }
                    emit(error_event(&e));
                }
            }
            return outcome;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use async_trait::async_trait;
    use chrono::NaiveDate;
    use std::sync::Arc;

    // ── pure helpers ──

    fn model(name: &str) -> ModelInfo {
        ModelInfo { name: name.into(), size: 0, family: None, parameter_size: None, quantization: None }
    }

    #[test]
    fn picks_small_gemma_first() {
        let names = |v: &[&str]| v.iter().map(|n| model(n)).collect::<Vec<_>>();
        assert_eq!(pick_default_model(&names(&["llama3.2:3b", "gemma4:e4b", "gemma4:e2b"])).as_deref(), Some("gemma4:e2b"));
        assert_eq!(pick_default_model(&names(&["qwen3:4b", "gemma3:4b"])).as_deref(), Some("gemma3:4b"));
        assert_eq!(pick_default_model(&names(&["gemma4:12b", "gemma3:4b"])).as_deref(), Some("gemma4:12b"));
        assert_eq!(pick_default_model(&names(&["nomic-embed-text", "qwen3:4b"])).as_deref(), Some("qwen3:4b"));
        assert_eq!(pick_default_model(&names(&["nomic-embed-text"])), None);
        assert_eq!(pick_default_model(&[]), None);
    }

    #[test]
    fn num_ctx_respects_the_model() {
        assert_eq!(effective_num_ctx(8192, Some(131072)), 8192);
        assert_eq!(effective_num_ctx(8192, Some(4096)), 4096);
        assert_eq!(effective_num_ctx(8192, None), 8192);
        assert_eq!(effective_num_ctx(8192, Some(1024)), 1024);
    }

    #[test]
    fn thinking_only_when_requested_and_supported() {
        let caps = |c: &[&str]| ModelCaps { capabilities: c.iter().map(|s| s.to_string()).collect(), context_length: None };
        let gemma4 = caps(&["completion", "vision", "tools", "thinking"]);
        let gemma3 = caps(&["completion", "vision"]);
        assert!(!effective_think(false, Some(&gemma4))); // the default: off, even for a thinking model
        assert!(effective_think(true, Some(&gemma4)));
        assert!(!effective_think(true, Some(&gemma3))); // would be a 400 from Ollama
        assert!(!effective_think(true, None)); // caps unknown: play safe
    }

    #[test]
    fn long_old_replies_are_shortened_at_sentence_ends() {
        let long = "First sentence here. ".repeat(40);
        let s = shorten_reply(&long, 30);
        assert!(s.ends_with(" …"));
        assert!(estimate_tokens(&s) <= 32);
        assert!(s.starts_with("First sentence here."));
        assert_eq!(shorten_reply("short.", 30), "short.");
        let blob = "x".repeat(1000);
        assert!(shorten_reply(&blob, 30).chars().count() < 100);
    }

    fn entry(role: Role, text: &str) -> HistoryEntry {
        HistoryEntry { id: String::new(), role, text: text.into(), ts: 0, partial: false }
    }

    #[test]
    fn window_drops_in_batches_and_never_starts_with_a_reply() {
        let entries: Vec<_> = (0..10).map(|i| entry(if i % 2 == 0 { Role::User } else { Role::Assistant }, &"word ".repeat(20))).collect();
        let each = message_tokens(&to_model_message(&entries[0], false));
        // everything fits
        let (start, msgs) = fit_window(&entries, 0, 100 * each, false);
        assert_eq!((start, msgs.len()), (0, 10));
        // room for ~7: 40% (4) dropped at once, not 3
        let (start, msgs) = fit_window(&entries, 0, 7 * each, false);
        assert_eq!(start, 4);
        assert_eq!(msgs.len(), 6);
        assert_eq!(msgs[0].role, Role::User);
        // same budget next turn → same start (stable prefix for the KV cache)
        assert_eq!(fit_window(&entries, start, 7 * each, false).0, 4);
        // nothing fits → empty
        let (start, msgs) = fit_window(&entries, 0, 0, false);
        assert_eq!((start, msgs.len()), (10, 0));
    }

    #[test]
    fn history_keeps_only_the_first_emotion_tag() {
        let m = to_model_message(&entry(Role::Assistant, "[[emo:smirk]] Hm. [[emo:smile]] Fine. [[aff:+1]]"), false);
        assert_eq!(m.content, "[[emo:smirk]] Hm. Fine.");
    }

    // ── full turns against a fake provider ──

    enum Script {
        Reply(Vec<&'static str>, EndReason),
        Fail(ErrorKind),
        /// Wait until cancelled after streaming these pieces.
        Hang(Vec<&'static str>),
    }

    struct Fake {
        models: Vec<ModelInfo>,
        context_length: Option<u32>,
        scripts: Mutex<Vec<Script>>,
        requests: Mutex<Vec<ChatRequest>>,
        /// Reported at the end of every finished reply.
        usage: Usage,
    }

    impl Fake {
        fn new(scripts: Vec<Script>) -> Self {
            Self {
                models: vec![model("gemma4:e2b")],
                context_length: Some(131072),
                scripts: Mutex::new(scripts),
                requests: Mutex::new(Vec::new()),
                usage: Usage { prompt: 100, completion: 10, cached: None },
            }
        }
    }

    #[async_trait]
    impl ChatProvider for Fake {
        async fn health(&self) -> Result<ProviderInfo, AiError> {
            Ok(ProviderInfo { version: "test".into() })
        }
        async fn list_models(&self) -> Result<Vec<ModelInfo>, AiError> {
            Ok(self.models.clone())
        }
        async fn model_caps(&self, _model: &str) -> Result<ModelCaps, AiError> {
            Ok(ModelCaps { capabilities: vec!["completion".into()], context_length: self.context_length })
        }
        async fn chat(
            &self,
            req: &ChatRequest,
            cancel: &CancellationToken,
            on_piece: &mut (dyn FnMut(Piece) -> Flow + Send),
        ) -> Result<StreamEnd, AiError> {
            self.requests.lock().unwrap().push(req.clone());
            let script = self.scripts.lock().unwrap().remove(0);
            match script {
                Script::Reply(pieces, reason) => {
                    for p in pieces {
                        if on_piece(Piece::Content(p.into())) == Flow::Stop {
                            return Ok(StreamEnd { reason: EndReason::SoftStop, usage: None });
                        }
                    }
                    Ok(StreamEnd { reason, usage: Some(self.usage) })
                }
                Script::Fail(kind) => Err(AiError::new(kind, "scripted")),
                Script::Hang(pieces) => {
                    for p in pieces {
                        on_piece(Piece::Content(p.into()));
                    }
                    cancel.cancelled().await;
                    Err(AiError::new(ErrorKind::Cancelled, "cancelled"))
                }
            }
        }
    }

    fn clock() -> Clock {
        Clock { local: NaiveDate::from_ymd_opt(2026, 11, 25).unwrap().and_hms_opt(14, 5, 0).unwrap(), ts_ms: 1_790_000_000_000 }
    }

    fn cfg() -> AiSettings {
        AiSettings { model: "gemma4:e2b".into(), ..AiSettings::default() }
    }

    async fn turn(svc: &ChatService, fake: &Fake, cfg: &AiSettings, text: &str) -> (Vec<ChatEvent>, TurnOutcome) {
        let events = Arc::new(Mutex::new(Vec::new()));
        let sink = events.clone();
        let emit = move |e: ChatEvent| sink.lock().unwrap().push(e);
        let (id, token) = svc.begin();
        let conf = ChatConfig { ai: cfg.clone(), persona: PersonaSettings::default() };
        let out = svc.run_turn(fake, &conf, text, clock(), token, &emit).await;
        svc.finish(id);
        let ev = events.lock().unwrap().clone();
        (ev, out)
    }

    fn deltas(events: &[ChatEvent]) -> String {
        events.iter().filter_map(|e| if let ChatEvent::Delta { text } = e { Some(text.as_str()) } else { None }).collect()
    }

    #[tokio::test]
    async fn a_turn_streams_and_is_stored() {
        let svc = ChatService::new();
        let fake = Fake::new(vec![Script::Reply(vec!["[[emo:smile]] ", "سلام!"], EndReason::Stop)]);
        let (ev, out) = turn(&svc, &fake, &cfg(), "  سلام  ").await;
        assert_eq!(out, TurnOutcome::default());
        assert!(matches!(&ev[0], ChatEvent::Start { model, .. } if model == "gemma4:e2b"));
        assert_eq!(deltas(&ev), "[[emo:smile]] سلام!");
        assert!(matches!(ev.last(), Some(ChatEvent::Done { reason: EndReason::Stop, usage: Some(_) })));

        let req = &fake.requests.lock().unwrap()[0];
        assert_eq!(req.messages[0].role, Role::System);
        assert!(req.messages[0].content.starts_with("You are Aura"));
        let last = req.messages.last().unwrap();
        assert_eq!(last.content, "(Wednesday 2026-11-25 14:05 · 4 Azar 1405 · mood: neutral)\nسلام");
        assert_eq!(req.options.num_ctx, 8192);
        assert_eq!(req.options.num_predict, 200);

        let h = svc.history();
        assert_eq!(h.len(), 2);
        assert_eq!((h[0].role, h[0].text.as_str()), (Role::User, "سلام"));
        assert_eq!((h[1].role, h[1].text.as_str(), h[1].partial), (Role::Assistant, "[[emo:smile]] سلام!", false));
    }

    #[tokio::test]
    async fn second_turn_sends_history_without_the_turn_line() {
        let svc = ChatService::new();
        let fake = Fake::new(vec![Script::Reply(vec!["Hi."], EndReason::Stop), Script::Reply(vec!["Sure."], EndReason::Stop)]);
        turn(&svc, &fake, &cfg(), "hello").await;
        turn(&svc, &fake, &cfg(), "again").await;
        let reqs = fake.requests.lock().unwrap();
        let roles: Vec<_> = reqs[1].messages.iter().map(|m| m.role).collect();
        assert_eq!(roles, vec![Role::System, Role::User, Role::Assistant, Role::User]);
        assert_eq!(reqs[1].messages[1].content, "hello");
        assert!(reqs[1].messages[3].content.ends_with("\nagain"));
    }

    #[tokio::test]
    async fn empty_model_is_picked_and_reported() {
        let svc = ChatService::new();
        let fake = Fake::new(vec![Script::Reply(vec!["Hi."], EndReason::Stop)]);
        let (_, out) = turn(&svc, &fake, &AiSettings::default(), "hi").await;
        assert_eq!(out.resolved_model.as_deref(), Some("gemma4:e2b"));
    }

    #[tokio::test]
    async fn no_installed_model_is_model_missing() {
        let svc = ChatService::new();
        let mut fake = Fake::new(vec![]);
        fake.models.clear();
        let (ev, _) = turn(&svc, &fake, &AiSettings::default(), "hi").await;
        assert!(matches!(ev.as_slice(), [ChatEvent::Error { kind: ErrorKind::ModelMissing, .. }]));
    }

    #[tokio::test]
    async fn chat_mode_soft_stops_after_three_sentences() {
        let svc = ChatService::new();
        let fake = Fake::new(vec![Script::Reply(vec!["One. Two. ", "Three. Four. Five."], EndReason::Stop)]);
        let (ev, _) = turn(&svc, &fake, &cfg(), "tell me something").await;
        assert_eq!(deltas(&ev), "One. Two. Three.");
        assert!(matches!(ev.last(), Some(ChatEvent::Done { reason: EndReason::SoftStop, .. })));
        assert_eq!(svc.history()[1].text, "One. Two. Three.");
    }

    #[tokio::test]
    async fn detail_mode_gets_the_bigger_budget() {
        let svc = ChatService::new();
        let fake = Fake::new(vec![Script::Reply(vec!["One. Two. Three. Four."], EndReason::Stop)]);
        let (ev, _) = turn(&svc, &fake, &cfg(), "explain how Rust ownership works").await;
        assert_eq!(deltas(&ev), "One. Two. Three. Four.");
        assert_eq!(fake.requests.lock().unwrap()[0].options.num_predict, 600);
    }

    #[tokio::test]
    async fn too_long_drops_history_and_retries_once() {
        let svc = ChatService::new();
        let fake = Fake::new(vec![
            Script::Reply(vec!["A."], EndReason::Stop),
            Script::Reply(vec!["B."], EndReason::Stop),
            Script::Fail(ErrorKind::TooLong),
            Script::Reply(vec!["C."], EndReason::Stop),
        ]);
        turn(&svc, &fake, &cfg(), "1").await;
        turn(&svc, &fake, &cfg(), "2").await;
        let (ev, _) = turn(&svc, &fake, &cfg(), "3").await;
        assert!(ev.iter().any(|e| matches!(e, ChatEvent::HistoryTrimmed { dropped: 2 })), "{ev:?}");
        assert!(matches!(ev.last(), Some(ChatEvent::Done { .. })));
        let reqs = fake.requests.lock().unwrap();
        assert_eq!(reqs[2].messages.len(), 6); // system + 4 history + new
        assert_eq!(reqs[3].messages.len(), 4); // oldest exchange dropped
    }

    #[tokio::test]
    async fn too_long_twice_is_reported() {
        let svc = ChatService::new();
        let fake = Fake::new(vec![Script::Reply(vec!["A."], EndReason::Stop), Script::Fail(ErrorKind::TooLong), Script::Fail(ErrorKind::TooLong)]);
        turn(&svc, &fake, &cfg(), "1").await;
        let (ev, _) = turn(&svc, &fake, &cfg(), "2").await;
        assert!(matches!(ev.last(), Some(ChatEvent::Error { kind: ErrorKind::TooLong, .. })));
    }

    #[tokio::test]
    async fn cancel_keeps_the_partial_reply() {
        let svc = Arc::new(ChatService::new());
        let fake = Arc::new(Fake::new(vec![Script::Hang(vec!["Half a "])]));
        let (svc2, fake2) = (svc.clone(), fake.clone());
        let task = tokio::spawn(async move { turn(&svc2, &fake2, &cfg(), "hi").await });
        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
        svc.cancel();
        let (ev, _) = task.await.unwrap();
        assert!(matches!(ev.last(), Some(ChatEvent::Error { kind: ErrorKind::Cancelled, .. })));
        let h = svc.history();
        assert_eq!((h[1].text.as_str(), h[1].partial), ("Half a ", true));
    }

    #[tokio::test]
    async fn a_new_turn_cancels_the_running_one_and_keeps_order() {
        let svc = Arc::new(ChatService::new());
        let fake = Arc::new(Fake::new(vec![Script::Hang(vec!["Partial"]), Script::Reply(vec!["Second."], EndReason::Stop)]));
        let (svc2, fake2) = (svc.clone(), fake.clone());
        let first = tokio::spawn(async move { turn(&svc2, &fake2, &cfg(), "first").await });
        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
        let (ev, _) = turn(&svc, &fake, &cfg(), "second").await;
        first.await.unwrap();
        assert!(matches!(ev.last(), Some(ChatEvent::Done { .. })));
        let texts: Vec<_> = svc.history().iter().map(|e| e.text.clone()).collect();
        assert_eq!(texts, vec!["first", "Partial", "second", "Second."]);
    }

    #[tokio::test]
    async fn clear_empties_history_and_window() {
        let svc = ChatService::new();
        let fake = Fake::new(vec![Script::Reply(vec!["A."], EndReason::Stop), Script::Reply(vec!["B."], EndReason::Stop)]);
        turn(&svc, &fake, &cfg(), "1").await;
        svc.clear();
        assert!(svc.history().is_empty());
        turn(&svc, &fake, &cfg(), "2").await;
        assert_eq!(fake.requests.lock().unwrap()[1].messages.len(), 2);
    }

    fn last_user_message(fake: &Fake, request: usize) -> String {
        fake.requests.lock().unwrap()[request].messages.last().unwrap().content.clone()
    }

    #[tokio::test]
    async fn a_huge_message_is_refused_before_anything_is_sent() {
        let svc = ChatService::new();
        let fake = Fake::new(vec![]);
        let small = AiSettings { num_ctx: 2048, ..cfg() };
        let (ev, _) = turn(&svc, &fake, &small, &"ب".repeat(3000)).await;
        assert!(matches!(ev.as_slice(), [ChatEvent::Error { kind: ErrorKind::InputTooLong, .. }]), "{ev:?}");
        assert!(fake.requests.lock().unwrap().is_empty());
        assert!(svc.history().is_empty(), "the refused message is not kept");
        // the same text fits a big context
        let fake = Fake::new(vec![Script::Reply(vec!["OK."], EndReason::Stop)]);
        let (ev, _) = turn(&svc, &fake, &cfg(), &"ب".repeat(3000)).await;
        assert!(matches!(ev.last(), Some(ChatEvent::Done { .. })));
    }

    #[tokio::test]
    async fn be_brief_after_two_soft_stops_in_chat_mode_only() {
        let svc = ChatService::new();
        let long = || Script::Reply(vec!["One. Two. Three. Four."], EndReason::Stop);
        let short = || Script::Reply(vec!["Ok."], EndReason::Stop);
        let fake = Fake::new(vec![long(), long(), long(), long(), short(), short()]);
        turn(&svc, &fake, &cfg(), "a").await;
        assert!(!last_user_message(&fake, 0).contains("(be brief)"));
        turn(&svc, &fake, &cfg(), "b").await;
        assert!(!last_user_message(&fake, 1).contains("(be brief)"), "one soft stop isn't enough");
        turn(&svc, &fake, &cfg(), "c").await;
        assert!(last_user_message(&fake, 2).contains("mood: neutral) (be brief)\nc"), "{}", last_user_message(&fake, 2));
        turn(&svc, &fake, &cfg(), "explain closures").await; // detail mode: not counted, no reminder
        assert!(!last_user_message(&fake, 3).contains("(be brief)"), "detail mode may be long");
        turn(&svc, &fake, &cfg(), "e").await; // chat window [soft, soft, soft] → brief
        assert!(last_user_message(&fake, 4).contains("(be brief)"));
        turn(&svc, &fake, &cfg(), "f").await; // [soft, soft, short] → still brief
        assert!(last_user_message(&fake, 5).contains("(be brief)"));
    }

    #[tokio::test]
    async fn the_mood_of_a_reply_reaches_the_next_turn_line() {
        let svc = ChatService::new();
        let fake = Fake::new(vec![Script::Reply(vec!["[[emo:sad]] ", "Oh no."], EndReason::Stop), Script::Reply(vec!["Hm."], EndReason::Stop)]);
        turn(&svc, &fake, &cfg(), "my cat is sick").await;
        assert_eq!(svc.mood(clock().local, clock().ts_ms), Mood::Sad);
        turn(&svc, &fake, &cfg(), "yeah").await;
        assert!(last_user_message(&fake, 1).contains("mood: sad)"), "{}", last_user_message(&fake, 1));
    }

    #[tokio::test]
    async fn fresh_start_keeps_the_panel_but_not_the_model_context() {
        let svc = ChatService::new();
        let fake = Fake::new(vec![Script::Reply(vec!["A."], EndReason::Stop), Script::Reply(vec!["B."], EndReason::Stop)]);
        turn(&svc, &fake, &cfg(), "1").await;
        svc.fresh_start();
        turn(&svc, &fake, &cfg(), "2").await;
        assert_eq!(fake.requests.lock().unwrap()[1].messages.len(), 2, "system + new message only");
        let view = svc.history_view();
        assert_eq!((view.entries.len(), view.window_start), (4, 2));
    }

    #[tokio::test]
    async fn real_prompt_sizes_calibrate_the_budget() {
        let svc = ChatService::new();
        let persona = PersonaSettings::default();
        let before = svc.budget(&cfg(), &persona, clock().local);
        assert_eq!((before.ratio, before.history, before.last_prompt), (1.0, 0, None));
        assert_eq!((before.num_ctx, before.safety, before.reply), (8192, 820, 200));
        assert_eq!(before.room, 8192 - 820 - before.persona - 200);
        assert_eq!(before.input_max, before.room / 2);

        let mut fake = Fake::new(vec![Script::Reply(vec!["[[emo:smile]] Hi."], EndReason::Stop)]);
        fake.usage = Usage { prompt: 6000, completion: 5, cached: Some(0) };
        turn(&svc, &fake, &cfg(), "hello").await;
        let after = svc.budget(&cfg(), &persona, clock().local);
        assert!(after.ratio > 1.5, "the estimate was low: {}", after.ratio);
        assert!(after.persona > before.persona && after.history > 0);
        assert_eq!((after.last_prompt, after.last_cached), (Some(6000), Some(0)));
        // another model has its own (unknown) ratio
        let other = AiSettings { model: "qwen3:4b".into(), ..cfg() };
        assert_eq!(svc.budget(&other, &persona, clock().local).ratio, 1.0);
    }

    #[tokio::test]
    async fn user_notes_cost_budget() {
        let svc = ChatService::new();
        let plain = svc.budget(&cfg(), &PersonaSettings::default(), clock().local);
        let notes = PersonaSettings { user_name: "Sara".into(), notes: "Always answer in English. ".repeat(20) };
        let with_notes = svc.budget(&cfg(), &notes, clock().local);
        assert!(with_notes.persona > plain.persona + 100);
        assert!(with_notes.room < plain.room);
    }

    #[tokio::test]
    async fn small_model_context_shrinks_the_request() {
        let svc = ChatService::new();
        let mut fake = Fake::new(vec![Script::Reply(vec!["A."], EndReason::Stop)]);
        fake.context_length = Some(4096);
        turn(&svc, &fake, &cfg(), "hi").await;
        let req = &fake.requests.lock().unwrap()[0];
        assert_eq!(req.options.num_ctx, 4096);
        assert!(!req.messages[0].content.contains("Examples of your voice"), "compact prompt below 8k");
    }
}
