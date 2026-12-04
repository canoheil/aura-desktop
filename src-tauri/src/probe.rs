//! "Personality test" for the selected model (docs/AI_PROVIDERS.md, "انتخاب مدل"): a Persian and an English
//! opener plus one question that tempts models into a long list, with exactly the prompt and options of a
//! real chat turn, but outside the conversation (nothing is stored in the history). Reports time to the
//! first word, generation speed, tool support, whether the reply starts with an emotion tag as the prompt
//! asks, and how often the soft stop had to cut a reply (a "chatty" model).

use crate::ai::{
    stream::ReplyLimiter,
    types::{AiError, ChatRequest, EndReason, ErrorKind, Flow, Message, ModelCaps, Piece, Role},
    ChatProvider,
};
use crate::chat::{self, caps_key, gen_options, or_cancel, resolve_model, soft_limit, ChatService};
use crate::persona::{self, Mood};
use crate::settings::{AiSettings, PersonaSettings};
use chrono::NaiveDateTime;
use serde::Serialize;
use std::time::Instant;
use tokio_util::sync::CancellationToken;

/// Emotions the prompt offers (docs/CHARACTER.md; same list as `EMOTIONS` in src/lib/chat/tags.ts).
pub const EMOTIONS: [&str; 11] = ["neutral", "smile", "happy", "smirk", "wink", "surprised", "sad", "annoyed", "shy", "sleepy", "thinking"];

/// The test messages: an everyday opener in each language, then a question small models love to answer
/// with a long list (should still be 1-3 sentences in chat mode).
pub const SAMPLES: [(Lang, &str); 3] = [
    (Lang::Fa, "سلام! امروز چطوری؟ چه خبر؟"),
    (Lang::En, "Hey, long day. What are you up to?"),
    (Lang::Fa, "به نظرت برای یادگیری برنامه‌نویسی از کجا شروع کنم؟"),
];

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Lang {
    Fa,
    En,
}

/// How well the reply follows "Start every reply with an emotion tag such as [[emo:smile]]".
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum TagCheck {
    /// Starts with a well-formed `[[emo:<known emotion>]]`.
    Exact,
    /// Has a tag the parser understands, but late or sloppy (`[emo:smile]`, `[[Smile]]`, `[[emo:joy]]`).
    Loose,
    /// No emotion tag at all: Aura's face won't follow the conversation with this model.
    Missing,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ProbeSample {
    pub lang: Lang,
    pub prompt: String,
    /// Raw reply (tags included; the UI strips them for display).
    pub reply: String,
    /// From sending the request to the first visible word (includes loading the model).
    pub first_token_ms: Option<u64>,
    pub total_ms: u64,
    /// Generated tokens (Ollama's count, or the number of streamed pieces after a soft stop).
    pub tokens: u32,
    pub tokens_per_sec: Option<f32>,
    pub end: EndReason,
    pub tag: TagCheck,
    /// The model produced hidden reasoning before answering.
    pub thought: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(tag = "type", rename_all = "snake_case", rename_all_fields = "camelCase")]
pub enum ProbeEvent {
    Start {
        model: String,
        num_ctx: u32,
        /// `/api/show` answered; if not, the flags below are unknown (shown as such).
        caps_known: bool,
        tools: bool,
        thinking: bool,
        vision: bool,
        context_length: Option<u32>,
    },
    SampleStart { lang: Lang, prompt: String },
    Delta { lang: Lang, text: String },
    SampleDone { sample: ProbeSample },
    Done,
    Error { kind: ErrorKind, message: String },
}

fn has_cap(caps: Option<&ModelCaps>, name: &str) -> bool {
    caps.is_some_and(|c| c.capabilities.iter().any(|x| x == name))
}

/// Inner text of every `[[...]]` / `[...]` group (no nesting, no newlines, short).
fn bracket_groups(text: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut rest = text;
    while let Some(open) = rest.find('[') {
        let after = rest[open..].trim_start_matches('[');
        let Some(close) = after.find(']') else { break };
        let inner = &after[..close];
        if !inner.contains('\n') && inner.chars().count() <= 48 {
            out.push(inner.to_string());
        }
        rest = &after[close..];
    }
    out
}

pub fn check_emotion_tag(reply: &str) -> TagCheck {
    let start = reply.trim_start();
    if let Some(rest) = start.strip_prefix("[[emo:") {
        if let Some(end) = rest.find("]]") {
            if EMOTIONS.contains(&&rest[..end]) {
                return TagCheck::Exact;
            }
        }
    }
    let loose = bracket_groups(reply).iter().any(|inner| {
        let s = inner.trim().to_lowercase();
        match s.split_once(':') {
            Some((kind, value)) => kind.trim() == "emo" && !value.trim().is_empty(),
            None => EMOTIONS.contains(&s.as_str()),
        }
    });
    if loose {
        TagCheck::Loose
    } else {
        TagCheck::Missing
    }
}

/// Tokens per second after the first token (the first one carries the prompt processing / load time).
pub fn tokens_per_sec(tokens: u32, first_token_ms: Option<u64>, total_ms: u64) -> Option<f32> {
    let first = first_token_ms?;
    let gen_ms = total_ms.checked_sub(first)?;
    (tokens >= 2 && gen_ms >= 100).then(|| (tokens - 1) as f32 * 1000.0 / gen_ms as f32)
}

fn error_event(e: &AiError) -> ProbeEvent {
    ProbeEvent::Error { kind: e.kind, message: e.message.clone() }
}

/// Runs the test; events always end with exactly one `Done` or `Error`. Returns the auto-picked model (if
/// the setting was empty) so the caller can remember it, like a chat turn does.
pub async fn run(
    chat: &ChatService,
    provider: &dyn ChatProvider,
    cfg: &AiSettings,
    persona_cfg: &PersonaSettings,
    now: NaiveDateTime,
    cancel: CancellationToken,
    emit: &(dyn Fn(ProbeEvent) + Send + Sync),
) -> Option<String> {
    let (model, picked) = match or_cancel(&cancel, resolve_model(provider, cfg)).await {
        Ok(m) => m,
        Err(e) => {
            emit(error_event(&e));
            return None;
        }
    };
    let caps = match or_cancel(&cancel, chat.caps_for(provider, &caps_key(&cfg.base_url, &model), &model)).await {
        Ok(c) => Some(c),
        Err(e) if matches!(e.kind, ErrorKind::Unreachable | ErrorKind::ModelMissing | ErrorKind::Cancelled) => {
            emit(error_event(&e));
            return picked;
        }
        Err(e) => {
            eprintln!("[aura] probe: no caps for {model} ({e})");
            None
        }
    };
    let limits = cfg.reply.chat;
    let options = gen_options(cfg, caps.as_ref(), limits);
    emit(ProbeEvent::Start {
        model: model.clone(),
        num_ctx: options.num_ctx,
        caps_known: caps.is_some(),
        tools: has_cap(caps.as_ref(), "tools"),
        thinking: has_cap(caps.as_ref(), "thinking"),
        vision: has_cap(caps.as_ref(), "vision"),
        context_length: caps.as_ref().and_then(|c| c.context_length),
    });
    let system = Message::new(Role::System, persona::system_prompt(persona_cfg, options.num_ctx, None, false));

    for (lang, prompt) in SAMPLES {
        emit(ProbeEvent::SampleStart { lang, prompt: prompt.to_string() });
        let req = ChatRequest {
            model: model.clone(),
            messages: vec![system.clone(), Message::new(Role::User, format!("{}\n{prompt}", persona::turn_line(now, Mood::Neutral, false)))],
            options: options.clone(),
            format: None,
            tools: None,
        };
        let mut reply = String::new();
        let mut limiter = ReplyLimiter::new(soft_limit(limits));
        let mut pieces = 0u32;
        let mut first_token_ms = None;
        let mut thought = false;
        let started = Instant::now();
        let result = provider
            .chat(&req, &cancel, &mut |piece| match piece {
                Piece::Thinking => {
                    thought = true;
                    Flow::Continue
                }
                Piece::Content(t) => {
                    pieces += 1;
                    let (kept, flow) = match limiter.feed(&t) {
                        Some(cut) => (t[..cut].to_string(), Flow::Stop),
                        None => (t, Flow::Continue),
                    };
                    if !kept.trim().is_empty() && first_token_ms.is_none() {
                        first_token_ms = Some(started.elapsed().as_millis() as u64);
                    }
                    if !kept.is_empty() {
                        reply.push_str(&kept);
                        emit(ProbeEvent::Delta { lang, text: kept });
                    }
                    flow
                }
                // No tools are offered in the probe.
                Piece::ToolCalls(_) => Flow::Continue,
            })
            .await;
        let total_ms = started.elapsed().as_millis() as u64;
        let end = match result {
            Ok(end) => end,
            Err(e) => {
                emit(error_event(&e));
                return picked;
            }
        };
        let tokens = end.usage.map(|u| u.completion).filter(|&n| n > 0).unwrap_or(pieces);
        emit(ProbeEvent::SampleDone {
            sample: ProbeSample {
                lang,
                prompt: prompt.to_string(),
                tag: check_emotion_tag(&reply),
                reply,
                first_token_ms,
                total_ms,
                tokens,
                tokens_per_sec: tokens_per_sec(tokens, first_token_ms, total_ms),
                end: end.reason,
                thought,
            },
        });
    }
    if cancel.is_cancelled() {
        emit(error_event(&chat::cancelled()));
    } else {
        emit(ProbeEvent::Done);
    }
    picked
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ai::types::{ModelInfo, ProviderInfo, StreamEnd, Usage};
    use async_trait::async_trait;
    use chrono::NaiveDate;
    use std::sync::{Arc, Mutex};

    #[test]
    fn emotion_tag_compliance() {
        assert_eq!(check_emotion_tag("[[emo:smile]] سلام!"), TagCheck::Exact);
        assert_eq!(check_emotion_tag("  [[emo:smirk]]Took you long enough."), TagCheck::Exact);
        assert_eq!(check_emotion_tag("Hi! [[emo:happy]]"), TagCheck::Loose);
        assert_eq!(check_emotion_tag("[emo:smile] hi"), TagCheck::Loose);
        assert_eq!(check_emotion_tag("[[Smile]] hi"), TagCheck::Loose);
        assert_eq!(check_emotion_tag("[[emo: Smile ]] hi"), TagCheck::Loose);
        assert_eq!(check_emotion_tag("[[emo:joyful]] hi"), TagCheck::Loose);
        assert_eq!(check_emotion_tag("[[act:wave]] سلام"), TagCheck::Missing);
        assert_eq!(check_emotion_tag("Hello there [1]"), TagCheck::Missing);
        assert_eq!(check_emotion_tag(""), TagCheck::Missing);
    }

    #[test]
    fn speed_ignores_the_first_token() {
        assert_eq!(tokens_per_sec(11, Some(500), 1500), Some(10.0));
        assert_eq!(tokens_per_sec(1, Some(500), 1500), None);
        assert_eq!(tokens_per_sec(20, None, 1500), None);
        assert_eq!(tokens_per_sec(20, Some(1500), 1550), None); // too short to measure
    }

    struct Fake {
        replies: Mutex<Vec<Vec<&'static str>>>,
        caps: Vec<&'static str>,
        requests: Mutex<Vec<ChatRequest>>,
    }

    #[async_trait]
    impl ChatProvider for Fake {
        async fn health(&self) -> Result<ProviderInfo, AiError> {
            Ok(ProviderInfo { version: "test".into() })
        }
        async fn list_models(&self) -> Result<Vec<ModelInfo>, AiError> {
            Ok(vec![ModelInfo { name: "gemma4:e2b".into(), size: 1, family: None, parameter_size: None, quantization: None }])
        }
        async fn model_caps(&self, _model: &str) -> Result<ModelCaps, AiError> {
            Ok(ModelCaps { capabilities: self.caps.iter().map(|s| s.to_string()).collect(), context_length: Some(131072) })
        }
        async fn chat(
            &self,
            req: &ChatRequest,
            _cancel: &CancellationToken,
            on_piece: &mut (dyn FnMut(Piece) -> Flow + Send),
        ) -> Result<StreamEnd, AiError> {
            self.requests.lock().unwrap().push(req.clone());
            let pieces = self.replies.lock().unwrap().remove(0);
            if pieces.is_empty() {
                return Err(AiError::new(ErrorKind::Unreachable, "gone"));
            }
            for p in pieces {
                if on_piece(Piece::Content(p.into())) == Flow::Stop {
                    return Ok(StreamEnd { reason: EndReason::SoftStop, usage: None });
                }
            }
            Ok(StreamEnd { reason: EndReason::Stop, usage: Some(Usage { prompt: 500, completion: 12, cached: None }) })
        }
    }

    fn now() -> NaiveDateTime {
        NaiveDate::from_ymd_opt(2026, 11, 25).unwrap().and_hms_opt(14, 5, 0).unwrap()
    }

    async fn probe(fake: &Fake, cfg: &AiSettings) -> (Vec<ProbeEvent>, Option<String>) {
        let events = Arc::new(Mutex::new(Vec::new()));
        let sink = events.clone();
        let emit = move |e: ProbeEvent| sink.lock().unwrap().push(e);
        let chat = ChatService::new();
        let picked = run(&chat, fake, cfg, &PersonaSettings::default(), now(), CancellationToken::new(), &emit).await;
        assert!(chat.history().is_empty(), "the test must not touch the conversation");
        let ev = events.lock().unwrap().clone();
        (ev, picked)
    }

    fn samples(ev: &[ProbeEvent]) -> Vec<ProbeSample> {
        ev.iter().filter_map(|e| if let ProbeEvent::SampleDone { sample } = e { Some(sample.clone()) } else { None }).collect()
    }

    #[tokio::test]
    async fn runs_both_languages_with_the_real_prompt() {
        let fake = Fake {
            replies: Mutex::new(vec![
                vec!["[[emo:smile]] [[act:wave]] ", "سلام!", " خوبم."],
                vec!["Hey. ", "[[emo:smirk]] ", "Same old."],
                vec!["[[emo:thinking]] ", "با پایتون."],
            ]),
            caps: vec!["completion", "tools", "thinking"],
            requests: Mutex::new(Vec::new()),
        };
        let cfg = AiSettings { model: String::new(), ..AiSettings::default() };
        let (ev, picked) = probe(&fake, &cfg).await;
        assert_eq!(picked.as_deref(), Some("gemma4:e2b"));
        assert!(matches!(&ev[0], ProbeEvent::Start { model, tools: true, thinking: true, vision: false, caps_known: true, num_ctx: 8192, .. } if model == "gemma4:e2b"));
        assert_eq!(ev.last(), Some(&ProbeEvent::Done));

        let s = samples(&ev);
        assert_eq!(s.len(), 3);
        assert_eq!((s[0].lang, s[0].tag, s[0].tokens), (Lang::Fa, TagCheck::Exact, 12));
        assert_eq!(s[0].reply, "[[emo:smile]] [[act:wave]] سلام! خوبم.");
        assert!(s[0].first_token_ms.is_some());
        assert_eq!((s[1].lang, s[1].tag, s[1].end), (Lang::En, TagCheck::Loose, EndReason::Stop));

        assert_eq!((s[2].lang, s[2].end), (Lang::Fa, EndReason::Stop));
        let reqs = fake.requests.lock().unwrap();
        assert_eq!(reqs.len(), 3);
        assert!(reqs[0].messages[0].content.starts_with("You are Aura"));
        assert_eq!(reqs[0].messages[1].content, format!("(Wednesday 2026-11-25 14:05 · 4 Azar 1405 · mood: neutral)\n{}", SAMPLES[0].1));
        assert!(!reqs[0].options.think, "thinking stays off unless the user asked for it");
        assert_eq!(reqs[0].options.num_predict, cfg.reply.chat.num_predict);
    }

    #[tokio::test]
    async fn soft_stop_is_reported_and_counted_by_pieces() {
        let fake = Fake {
            replies: Mutex::new(vec![vec!["[[emo:happy]] ", "یک.", " دو.", " سه.", " چهار.", " پنج."], vec!["[[emo:neutral]] ", "ok."], vec!["ok."]]),
            caps: vec!["completion"],
            requests: Mutex::new(Vec::new()),
        };
        let cfg = AiSettings { model: "gemma4:e2b".into(), ..AiSettings::default() };
        let (ev, picked) = probe(&fake, &cfg).await;
        assert_eq!(picked, None);
        let s = samples(&ev);
        assert_eq!(s[0].end, EndReason::SoftStop);
        assert!(s[0].reply.ends_with("سه."), "{}", s[0].reply);
        assert_eq!(s[0].tokens, 5);
    }

    #[tokio::test]
    async fn a_failing_sample_ends_with_one_error() {
        let fake = Fake { replies: Mutex::new(vec![vec![]]), caps: vec!["completion"], requests: Mutex::new(Vec::new()) };
        let cfg = AiSettings { model: "gemma4:e2b".into(), ..AiSettings::default() };
        let (ev, _) = probe(&fake, &cfg).await;
        assert!(matches!(ev.last(), Some(ProbeEvent::Error { kind: ErrorKind::Unreachable, .. })));
        assert_eq!(ev.iter().filter(|e| matches!(e, ProbeEvent::Error { .. } | ProbeEvent::Done)).count(), 1);
    }
}
