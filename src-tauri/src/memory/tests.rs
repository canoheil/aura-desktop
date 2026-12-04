//! Memory end to end: the chat service with a SQLite store (in memory) and a fake provider that answers
//! chat turns with a fixed reply and memory passes (requests with a JSON `format`) from a queue.

use super::facts::{Category, FactSource};
use super::store::Store;
use super::*;
use crate::ai::types::{ChatEvent, EndReason, ModelCaps, ModelInfo, ProviderInfo, StreamEnd};
use crate::chat::Clock;
use crate::settings::AiSettings;
use async_trait::async_trait;
use chrono::NaiveDate;
use std::collections::VecDeque;
use std::sync::{Arc, Mutex};

struct Fake {
    /// Answers for memory-pass requests, in order (empty: `{"facts": []}`).
    json: Mutex<VecDeque<String>>,
    requests: Mutex<Vec<ChatRequest>>,
}

impl Fake {
    fn new() -> Self {
        Self { json: Mutex::new(VecDeque::new()), requests: Mutex::new(Vec::new()) }
    }

    fn answer(&self, json: &str) {
        self.json.lock().unwrap().push_back(json.to_string());
    }

    fn requests(&self) -> Vec<ChatRequest> {
        self.requests.lock().unwrap().clone()
    }

    fn pass_requests(&self) -> Vec<ChatRequest> {
        self.requests().into_iter().filter(|r| r.format.is_some()).collect()
    }

    fn last_chat(&self) -> ChatRequest {
        self.requests().into_iter().rev().find(|r| r.format.is_none()).expect("no chat request")
    }
}

#[async_trait]
impl ChatProvider for Fake {
    async fn health(&self) -> Result<ProviderInfo, AiError> {
        Ok(ProviderInfo { version: "test".into() })
    }
    async fn list_models(&self) -> Result<Vec<ModelInfo>, AiError> {
        Ok(vec![ModelInfo { name: "gemma4:e2b".into(), size: 0, family: None, parameter_size: None, quantization: None }])
    }
    async fn model_caps(&self, _model: &str) -> Result<ModelCaps, AiError> {
        Ok(ModelCaps { capabilities: vec!["completion".into()], context_length: Some(131072) })
    }
    async fn chat(
        &self,
        req: &ChatRequest,
        _cancel: &CancellationToken,
        on_piece: &mut (dyn FnMut(Piece) -> Flow + Send),
    ) -> Result<StreamEnd, AiError> {
        self.requests.lock().unwrap().push(req.clone());
        let text = if req.format.is_some() {
            self.json.lock().unwrap().pop_front().unwrap_or_else(|| "{\"facts\": []}".into())
        } else {
            "[[emo:smile]] باشه.".into()
        };
        on_piece(Piece::Content(text));
        Ok(StreamEnd { reason: EndReason::Stop, usage: None })
    }
}

fn clock() -> Clock {
    Clock { local: NaiveDate::from_ymd_opt(2026, 11, 25).unwrap().and_hms_opt(14, 5, 0).unwrap(), ts_ms: 1_795_640_700_000 }
}

fn conf(num_ctx: u32) -> ChatConfig {
    ChatConfig {
        ai: AiSettings { model: "gemma4:e2b".into(), num_ctx, ..AiSettings::default() },
        persona: PersonaSettings { user_name: "Kano".into(), notes: String::new() },
        tools: Default::default(),
    }
}

fn utc() -> FixedOffset {
    FixedOffset::east_opt(0).unwrap()
}

fn service() -> (Arc<Store>, ChatService) {
    let store = Arc::new(Store::open_in_memory().unwrap());
    let svc = ChatService::with_store(store.clone());
    (store, svc)
}

async fn turn(svc: &ChatService, fake: &Fake, conf: &ChatConfig, text: &str) -> (Vec<ChatEvent>, crate::chat::TurnOutcome) {
    let events = Arc::new(Mutex::new(Vec::new()));
    let sink = events.clone();
    let emit = move |e: ChatEvent| sink.lock().unwrap().push(e);
    let (id, token) = svc.begin();
    let out = svc.run_turn(fake, conf, text, clock(), token, &emit).await;
    svc.finish(id);
    let ev = events.lock().unwrap().clone();
    (ev, out)
}

async fn pass(svc: &ChatService, fake: &Fake, conf: &ChatConfig) -> PassReport {
    run_pass(svc, fake, conf, utc(), 42, &CancellationToken::new()).await.expect("memory pass failed")
}

#[test]
fn remember_phrases_are_recognized() {
    for yes in ["یادت باشه فردا جلسه دارم", "یادت‌باشه", "یادت  بمونه اسمم کانوئه", "Remember: I hate mornings", "don't forget my birthday"] {
        assert!(asks_to_remember(yes), "{yes}");
    }
    for no in ["سلام", "یادته دیروز چی گفتم؟", "how are you"] {
        assert!(!asks_to_remember(no), "{no}");
    }
}

#[test]
fn the_prompt_block_fits_its_cap_with_identity_first() {
    let p = PersonaSettings { user_name: "Kano".into(), notes: String::new() };
    let mut all = Vec::new();
    for i in 0..30 {
        all.push(Fact { id: i, text: format!("Kano likes thing number {i} quite a lot."), category: Category::Preference, importance: 5, source: FactSource::Pass, created_at: 0, updated_at: i });
    }
    all.push(Fact { id: 99, text: "Kano is a developer.".into(), category: Category::Identity, importance: 1, source: FactSource::Pass, created_at: 0, updated_at: 0 });
    let summary = "They talked about many things. ".repeat(20);
    let compact = prompt_block(&p, &all, &summary, true).unwrap();
    assert!(estimate_tokens(&compact) <= MEMORY_CAP_COMPACT + 4, "{} tokens:\n{compact}", estimate_tokens(&compact));
    assert!(compact.starts_with("About Kano:\n- Kano is a developer.\n"), "{compact}");
    assert!(compact.contains("\nEarlier: They talked"));
    let standard = prompt_block(&p, &all, &summary, false).unwrap();
    assert!(standard.len() > compact.len() && estimate_tokens(&standard) <= MEMORY_CAP_STANDARD + 4);
    assert_eq!(prompt_block(&p, &[], "", true), None);
}

#[tokio::test]
async fn the_conversation_continues_after_a_restart() {
    let (store, svc) = service();
    let fake = Fake::new();
    turn(&svc, &fake, &conf(8192), "سلام، من کانوام").await;
    drop(svc);

    let svc = ChatService::with_store(store.clone());
    let view = svc.history_view();
    assert_eq!((view.entries.len(), view.window_start), (2, 0));
    assert_eq!(view.entries[0].text, "سلام، من کانوام");
    turn(&svc, &fake, &conf(8192), "خوبی؟").await;
    let req = fake.last_chat();
    assert_eq!(req.messages.len(), 4, "system + the old exchange + the new message");
    assert_eq!(req.messages[1].content, "سلام، من کانوام");
    assert_eq!(store.recent_messages(10).unwrap().len(), 4);
}

#[tokio::test]
async fn a_pass_learns_facts_that_reach_the_prompt() {
    let (store, svc) = service();
    let fake = Fake::new();
    let (_, out) = turn(&svc, &fake, &conf(8192), "من یه گربه دارم به اسم موچی").await;
    assert!(!out.memory_now, "nothing urgent: waits for idle");
    fake.answer(r#"{"facts": [{"text": "Kano has a cat named Mochi.", "category": "identity", "importance": 4}]}"#);
    let report = pass(&svc, &fake, &conf(8192)).await;
    assert_eq!(report.learned.len(), 1);
    assert!(report.changed && !report.folded);

    let req = &fake.pass_requests()[0];
    assert_eq!(req.options.num_ctx, 8192, "same context as chat: no model reload");
    assert!(!req.options.think);
    assert!(req.messages[1].content.contains("Kano: من یه گربه دارم به اسم موچی"));
    assert!(req.messages[1].content.contains("Aura: باشه."));
    assert_eq!(store.markers().unwrap().facts_upto, store.max_message_id().unwrap());

    // nothing new: no request at all
    let before = fake.requests().len();
    assert_eq!(pass(&svc, &fake, &conf(8192)).await, PassReport::default());
    assert_eq!(fake.requests().len(), before);

    turn(&svc, &fake, &conf(8192), "چه خبر؟").await;
    let system = &fake.last_chat().messages[0].content;
    assert!(system.contains("About Kano:\n- Kano has a cat named Mochi."), "{system}");
    assert!(svc.budget(&conf(8192).ai, &conf(8192).persona, &conf(8192).tools, clock().local).memory > 0);
}

#[tokio::test]
async fn remember_asks_for_a_pass_right_away() {
    let (_store, svc) = service();
    let fake = Fake::new();
    let (_, out) = turn(&svc, &fake, &conf(8192), "یادت باشه فردا تولد مامانمه").await;
    assert!(out.memory_now);
}

#[tokio::test]
async fn fresh_start_folds_everything_into_the_summary() {
    let (store, svc) = service();
    let fake = Fake::new();
    turn(&svc, &fake, &conf(8192), "امروز رفتیم کوه").await;
    turn(&svc, &fake, &conf(8192), "خیلی خسته‌ام").await;
    assert!(svc.fresh_start());
    let m = store.markers().unwrap();
    assert_eq!(m.window_after, store.max_message_id().unwrap());
    assert!(has_work(&store));

    fake.answer(r#"{"facts": [], "summary": "On Nov 25 Kano went hiking and was tired."}"#);
    let report = pass(&svc, &fake, &conf(8192)).await;
    assert!(report.folded && report.learned.is_empty());
    let req = &fake.pass_requests()[0];
    assert!(req.format.as_ref().unwrap()["required"].to_string().contains("summary"));
    assert!(req.messages[1].content.contains("OLDER MESSAGES:"));
    let m = store.markers().unwrap();
    assert_eq!((m.summary_upto, m.window_after), (m.window_after, store.max_message_id().unwrap()));
    assert!(!has_work(&store));

    turn(&svc, &fake, &conf(8192), "سلام دوباره").await;
    let req = fake.last_chat();
    assert_eq!(req.messages.len(), 2, "the old part only as a summary");
    assert!(req.messages[0].content.contains("Earlier: On Nov 25 Kano went hiking and was tired."));
}

#[tokio::test]
async fn a_long_conversation_is_compacted_at_70_percent() {
    let (store, svc) = service();
    let fake = Fake::new();
    let small = conf(2048);
    let long = "این یه پیام نسبتاً بلنده که فقط برای پر کردن تاریخچه است. ".repeat(4);
    let mut due = false;
    for _ in 0..12 {
        let (ev, out) = turn(&svc, &fake, &small, &long).await;
        assert!(!ev.iter().any(|e| matches!(e, ChatEvent::HistoryTrimmed { .. })), "compaction should come first");
        if out.memory_now {
            due = true;
            break;
        }
    }
    assert!(due, "the window never reached 70%");
    let target = svc.compaction_target().expect("a compaction target");
    let start_before = svc.history_view().window_start;

    fake.answer(r#"{"facts": [], "summary": "Kano sent long test messages."}"#);
    let report = pass(&svc, &fake, &small).await;
    assert!(report.folded);
    let m = store.markers().unwrap();
    assert!(m.summary_upto >= target && m.window_after >= target);
    let view = svc.history_view();
    assert!(view.window_start > start_before, "the folded part left the window");
    assert_ne!(view.entries[view.window_start].role, crate::ai::types::Role::Assistant);
    assert_eq!(store.summary().unwrap(), "Kano sent long test messages.");
}

#[tokio::test]
async fn the_hard_threshold_marks_a_pending_summary() {
    let (store, svc) = service();
    let fake = Fake::new();
    let small = conf(2048);
    let long = "این یه پیام نسبتاً بلنده که فقط برای پر کردن تاریخچه است. ".repeat(4);
    let mut trimmed = false;
    for _ in 0..20 {
        // no pass in between: the user types too fast
        let (ev, out) = turn(&svc, &fake, &small, &long).await;
        if ev.iter().any(|e| matches!(e, ChatEvent::HistoryTrimmed { .. })) {
            trimmed = true;
            assert!(out.memory_now, "pending summary → pass right after the reply");
            break;
        }
    }
    assert!(trimmed);
    let m = store.markers().unwrap();
    assert!(m.window_after > m.summary_upto, "{m:?}");
    // the restarted app starts from the same window
    let view = svc.history_view();
    let again = ChatService::with_store(store.clone()).history_view();
    assert_eq!(again.window_start, view.window_start);
}

#[tokio::test]
async fn unreadable_answers_are_retried_then_skipped() {
    let (store, svc) = service();
    let fake = Fake::new();
    turn(&svc, &fake, &conf(8192), "سلام").await;
    for attempt in 1..=2 {
        fake.answer("I can't do JSON, sorry");
        let err = run_pass(&svc, &fake, &conf(8192), utc(), 1, &CancellationToken::new()).await.unwrap_err();
        assert_eq!(err.kind, ErrorKind::Provider, "attempt {attempt}");
        assert_eq!(store.markers().unwrap().facts_upto, 0);
    }
    fake.answer("still no");
    let report = pass(&svc, &fake, &conf(8192)).await;
    assert!(report.changed && report.learned.is_empty());
    assert!(!has_work(&store), "skipped after three failures");
}

#[tokio::test]
async fn a_cancelled_pass_writes_nothing() {
    let (store, svc) = service();
    let fake = Fake::new();
    turn(&svc, &fake, &conf(8192), "سلام").await;
    let token = CancellationToken::new();
    token.cancel();
    let err = run_pass(&svc, &fake, &conf(8192), utc(), 1, &token).await.unwrap_err();
    assert_eq!(err.kind, ErrorKind::Cancelled);
    assert_eq!(store.markers().unwrap(), store::Markers::default());
}

#[tokio::test]
async fn clearing_deletes_the_stored_conversation_but_not_the_facts() {
    let (store, svc) = service();
    let fake = Fake::new();
    turn(&svc, &fake, &conf(8192), "سلام").await;
    store.add_fact("Kano likes tea.", Category::Preference, 3, FactSource::User, 1).unwrap();
    svc.clear();
    assert_eq!(store.message_count().unwrap(), 0);
    assert_eq!(store.facts().unwrap().len(), 1);
    assert!(ChatService::with_store(store.clone()).history_view().entries.is_empty());
}

#[tokio::test]
async fn a_refused_long_message_is_not_stored() {
    let (store, svc) = service();
    let fake = Fake::new();
    let wall = "خیلی طولانی ".repeat(2000);
    let (ev, _) = turn(&svc, &fake, &conf(2048), &wall).await;
    assert!(matches!(ev.last(), Some(ChatEvent::Error { kind: ErrorKind::InputTooLong, .. })));
    assert_eq!(store.message_count().unwrap(), 0);
}
