//! Long-term memory (phase 4, docs/ARCHITECTURE.md "حافظه" and "چرخه عمر تاریخچه"):
//!
//! - every message is stored in SQLite (`store`), so after a restart the conversation simply continues;
//! - a background **memory pass** (`run_pass`) reads new messages for lasting facts and folds messages that
//!   leave the model's window into a short running summary. It runs after 2 minutes idle, right after a
//!   reply when the history passes 70% of its budget (compaction) or messages left the window unsummarized
//!   (the 100% hard threshold), after "شروع تازه", and when the user says "یادت باشه / remember";
//! - facts and summary go into the system prompt as the `memory` block (`prompt_block`), which changes only
//!   after a pass, so the KV cache stays valid between passes.
//!
//! Chat has priority: sending a message cancels a running pass (Ollama runs one request at a time on one
//! GPU, so the reply must not wait behind it); it runs again after the reply.

pub mod facts;
pub mod pass;
pub mod store;

use crate::ai::{
    types::{AiError, ChatRequest, ErrorKind, Flow, GenOptions, Piece},
    ChatProvider,
};
use crate::chat::{caps_key, cancelled, effective_num_ctx, or_cancel, resolve_model, shorten_reply, ChatConfig, ChatService};
use crate::persona;
use crate::settings::PersonaSettings;
use crate::tokens::{estimate_tokens, scaled};
use chrono::FixedOffset;
use facts::{ranked, Fact};
use pass::{PassInput, PASS_KNOWN_FACTS, PASS_NUM_PREDICT, PASS_TEMPERATURE};
use std::sync::atomic::Ordering;
use store::{PassCommit, StoredMessage};
use tokio_util::sync::CancellationToken;

/// Token cap of the `memory` block (docs/ARCHITECTURE.md "حالت‌ها").
pub const MEMORY_CAP_COMPACT: usize = 160;
pub const MEMORY_CAP_STANDARD: usize = 400;
/// Share of the cap the summary may take when there are facts to show too.
const SUMMARY_SHARE: f32 = 0.5;
/// One pass handles at most this many chunks (a long backlog, e.g. after a big import, continues later).
const MAX_ROUNDS: u32 = 3;
/// Messages read from the database per chunk at most.
const MAX_CHUNK_MESSAGES: usize = 300;
/// After this many unreadable answers in a row the chunk is skipped (so a model that can't do JSON doesn't
/// burn the GPU every two minutes forever).
const MAX_FAILURES: u32 = 3;
/// Share of `num_ctx` kept free for estimation error (same as chat).
const SAFETY_MARGIN: f32 = 0.10;

/// Phrases that ask Aura to remember something: the pass runs right after the reply instead of waiting.
const REMEMBER_PHRASES: [&str; 7] = ["یادت باشه", "یادت بمونه", "یادت نره", "به خاطر بسپار", "بخاطر بسپار", "remember", "don't forget"];

pub fn asks_to_remember(text: &str) -> bool {
    let lower = text.to_lowercase();
    // ZWNJ / spacing variants of the Persian phrases ("یادت‌باشه").
    let squashed: String = lower.chars().filter(|c| !c.is_whitespace() && *c != '\u{200c}').collect();
    REMEMBER_PHRASES.iter().any(|p| {
        let p_squashed: String = p.chars().filter(|c| !c.is_whitespace()).collect();
        lower.contains(p) || squashed.contains(&p_squashed)
    })
}

/// The `memory` block for the system prompt: as many facts as fit the cap (identity first, then by
/// importance and recency, see `facts::ranked`) and the summary. Deliberately not "relevant to the last
/// message": a block that changes every turn would invalidate the KV cache every turn.
pub fn prompt_block(persona_cfg: &PersonaSettings, all: &[Fact], summary: &str, compact: bool) -> Option<String> {
    let cap = if compact { MEMORY_CAP_COMPACT } else { MEMORY_CAP_STANDARD };
    let header = 8;
    let mut summary = summary.trim().to_string();
    let summary_cap = if all.is_empty() { cap - header } else { (cap as f32 * SUMMARY_SHARE) as usize };
    if !summary.is_empty() && estimate_tokens(&summary) > summary_cap {
        summary = shorten_reply(&summary, summary_cap.saturating_sub(4));
    }
    let summary_cost = if summary.is_empty() { 0 } else { estimate_tokens(&summary) + 3 };
    let mut used = header + summary_cost;
    let mut chosen: Vec<&str> = Vec::new();
    for f in ranked(all) {
        let cost = estimate_tokens(&f.text) + 2;
        if used + cost > cap {
            continue; // a shorter, less important one may still fit
        }
        used += cost;
        chosen.push(&f.text);
    }
    persona::memory_block(persona_cfg, &chosen, &summary)
}

/// Result of one memory pass.
#[derive(Debug, Default, Clone, PartialEq)]
pub struct PassReport {
    /// Facts added or changed (for the "یادم موند ✓" hint).
    pub learned: Vec<Fact>,
    /// Messages were folded into the summary.
    pub folded: bool,
    /// Something was written (facts, summary or markers).
    pub changed: bool,
}

/// How many of `msgs` (in order) fit `budget` transcript tokens. At least one, so a single huge message
/// can never block the pass (it is shortened in the transcript anyway).
fn fitting(msgs: &[StoredMessage], name: &str, budget: usize) -> usize {
    let mut used = 0;
    for (i, m) in msgs.iter().enumerate() {
        used += pass::transcript_tokens(m, name);
        if used > budget {
            return i.max(1); // i < len here
        }
    }
    msgs.len()
}

fn db_err(e: rusqlite::Error) -> AiError {
    AiError::new(ErrorKind::Provider, format!("memory database: {e}"))
}

/// Runs the memory pass until everything is processed (at most `MAX_ROUNDS` chunks), unless cancelled.
/// Holds the chat's turn lock, so it never overlaps a reply. `now_ms` stamps the written facts.
pub async fn run_pass(
    chat: &ChatService,
    provider: &dyn ChatProvider,
    conf: &ChatConfig,
    tz: FixedOffset,
    now_ms: i64,
    cancel: &CancellationToken,
) -> Result<PassReport, AiError> {
    let mut report = PassReport::default();
    let Some(store) = chat.store() else { return Ok(report) };
    let _turns = tokio::select! {
        biased;
        _ = cancel.cancelled() => return Err(cancelled()),
        guard = chat.lock_turns() => guard,
    };
    let name = match conf.persona.user_name.trim() {
        "" => "the user",
        n => n,
    };
    let mut model: Option<(String, GenOptions, String)> = None;

    for _round in 0..MAX_ROUNDS {
        if cancel.is_cancelled() {
            return Err(cancelled());
        }
        let epoch = store.epoch().map_err(db_err)?;
        let markers = store.markers().map_err(db_err)?;
        let max_id = store.max_message_id().map_err(db_err)?;
        let target = markers.window_after.max(chat.compaction_target().unwrap_or(0)).min(max_id);
        let need_fold = target > markers.summary_upto;
        let need_facts = max_id > markers.facts_upto;
        if !need_fold && !need_facts {
            break;
        }

        // ── model (resolved once per pass; same num_ctx and keep_alive as chat, so Ollama doesn't reload it) ──
        if model.is_none() {
            let (m, _) = or_cancel(cancel, resolve_model(provider, &conf.ai)).await?;
            let key = caps_key(&conf.ai.base_url, &m);
            let caps = match or_cancel(cancel, chat.caps_for(provider, &key, &m)).await {
                Ok(c) => Some(c),
                Err(e) if matches!(e.kind, ErrorKind::Unreachable | ErrorKind::ModelMissing | ErrorKind::Cancelled) => return Err(e),
                Err(_) => None,
            };
            let options = GenOptions {
                num_ctx: effective_num_ctx(conf.ai.num_ctx, caps.as_ref().and_then(|c| c.context_length)),
                temperature: PASS_TEMPERATURE,
                num_predict: PASS_NUM_PREDICT,
                keep_alive: conf.ai.keep_alive.clone(),
                think: false,
            };
            model = Some((m, options, key));
        }
        let Some((model_name, options, key)) = model.as_ref() else { break };
        let ratio = chat.token_ratio(key);

        // ── material ──
        let all_facts = store.facts().map_err(db_err)?;
        let known: Vec<&Fact> = ranked(&all_facts).into_iter().take(PASS_KNOWN_FACTS).collect();
        let summary = store.summary().map_err(db_err)?;
        let older_all = if need_fold { store.messages_between(markers.summary_upto, target, MAX_CHUNK_MESSAGES).map_err(db_err)? } else { Vec::new() };
        let recent_after = if need_fold { target.max(markers.facts_upto) } else { markers.facts_upto };
        let recent_all = store.messages_between(recent_after, max_id, MAX_CHUNK_MESSAGES).map_err(db_err)?;

        let probe = PassInput { name, known: &known, summary: &summary, older: &older_all, recent: &[], tz };
        let usable = (options.num_ctx as f32 * (1.0 - SAFETY_MARGIN)) as usize;
        let room = usable.saturating_sub(PASS_NUM_PREDICT as usize + scaled(pass::base_tokens(&probe), ratio));
        let mut budget = (room as f32 / ratio) as usize;
        let n_older = if older_all.is_empty() { 0 } else { fitting(&older_all, name, budget) };
        let older = &older_all[..n_older];
        budget = budget.saturating_sub(older.iter().map(|m| pass::transcript_tokens(m, name)).sum());
        // The recent part only once the older part is complete (the next round continues otherwise).
        let recent: &[StoredMessage] = if n_older < older_all.len() || recent_all.is_empty() || budget < 64 {
            &[]
        } else {
            &recent_all[..fitting(&recent_all, name, budget)]
        };
        if older.is_empty() && recent.is_empty() {
            break;
        }
        let input = PassInput { recent, older, ..probe };
        let req = ChatRequest {
            model: model_name.clone(),
            messages: pass::build_messages(&input),
            options: options.clone(),
            format: Some(pass::schema(!older.is_empty())),
            tools: None,
        };

        // ── ask ──
        let mut raw = String::new();
        provider
            .chat(&req, cancel, &mut |piece| {
                if let Piece::Content(t) = piece {
                    raw.push_str(&t);
                }
                Flow::Continue
            })
            .await?;
        if cancel.is_cancelled() {
            return Err(cancelled());
        }

        let read_upto = recent.last().or(older.last()).map(|m| m.id).unwrap_or(markers.facts_upto);
        let fold_upto = older.last().map(|m| m.id);
        let mut commit = PassCommit {
            epoch,
            now: now_ms,
            facts_upto: Some(read_upto),
            summary_upto: fold_upto,
            window_after: fold_upto,
            ..PassCommit::default()
        };
        match pass::parse_output(&raw) {
            Ok(out) => {
                chat.pass_failures.store(0, Ordering::Relaxed);
                let merged = facts::merge(&all_facts, &out.facts);
                for (text, why) in &merged.skipped {
                    eprintln!("[aura] memory: skipped fact ({why}): {text}");
                }
                commit.inserts = merged.inserts;
                commit.updates = merged.updates;
                if fold_upto.is_some() {
                    match out.summary {
                        Some(s) => commit.summary = Some(s),
                        None => eprintln!("[aura] memory: no summary in the answer; keeping the old one"),
                    }
                }
            }
            Err(e) => {
                let failures = chat.pass_failures.fetch_add(1, Ordering::Relaxed) + 1;
                eprintln!("[aura] memory: unreadable answer ({e}), attempt {failures}: {}", raw.chars().take(300).collect::<String>());
                if failures < MAX_FAILURES {
                    return Err(AiError::new(ErrorKind::Provider, format!("memory pass: {e}")));
                }
                eprintln!("[aura] memory: skipping these messages after {failures} failed attempts");
                chat.pass_failures.store(0, Ordering::Relaxed);
            }
        }

        let Some(learned) = store.apply_pass(&commit).map_err(db_err)? else {
            // The conversation was deleted meanwhile.
            return Ok(report);
        };
        report.changed = true;
        report.folded |= fold_upto.is_some();
        report.learned.extend(learned);
        chat.sync_window_from_store();
    }
    Ok(report)
}

/// The window moved or messages are unread: a pass has work to do.
pub fn has_work(store: &store::Store) -> bool {
    let (Ok(m), Ok(max_id)) = (store.markers(), store.max_message_id()) else { return false };
    m.window_after > m.summary_upto || max_id > m.facts_upto
}

/// The user's own wording of a fact (memory tab): cleaned, or `None` when empty.
pub fn user_fact_text(text: &str) -> Option<String> {
    let t = facts::clean_text(text, facts::MAX_FACT_CHARS);
    (!t.is_empty()).then_some(t)
}

#[cfg(test)]
mod tests;
