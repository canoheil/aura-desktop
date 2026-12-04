//! Pure streaming helpers (no I/O, fully unit-tested):
//! - `LineSplitter`: NDJSON framing over arbitrary byte chunks (lines and UTF-8 sequences may be split anywhere)
//! - `parse_chat_line`: one Ollama `/api/chat` stream object → content / tool calls / done / error
//! - `ReplyLimiter`: the soft stop — end the reply at the first sentence end after it got long enough
//!   (docs/ARCHITECTURE.md, "کنترل طول جواب")
//! - `compact_tags`: shrink a stored reply's inline tags before it's sent back to the model as history

use super::types::{EndReason, Piece, ToolCall, ToolFunction, Usage};
use serde::Deserialize;

// ───────────────────────────── NDJSON framing ─────────────────────────────

/// Splits a byte stream into complete lines. Bytes are buffered (not chars), so a multi-byte UTF-8
/// character split across two network chunks is reassembled before decoding.
#[derive(Debug, Default)]
pub struct LineSplitter {
    buf: Vec<u8>,
}

/// A single stream line longer than this is garbage (or a hostile server): drop it instead of growing forever.
const MAX_LINE_BYTES: usize = 4 * 1024 * 1024;

impl LineSplitter {
    pub fn push(&mut self, chunk: &[u8]) -> Vec<String> {
        let mut lines = Vec::new();
        for &b in chunk {
            if b == b'\n' {
                if let Some(line) = Self::decode(&self.buf) {
                    lines.push(line);
                }
                self.buf.clear();
            } else if self.buf.len() < MAX_LINE_BYTES {
                self.buf.push(b);
            }
        }
        lines
    }

    /// The trailing line without a final newline, if any.
    pub fn finish(&mut self) -> Option<String> {
        let line = Self::decode(&self.buf);
        self.buf.clear();
        line
    }

    fn decode(bytes: &[u8]) -> Option<String> {
        let s = String::from_utf8_lossy(bytes);
        let s = s.trim();
        (!s.is_empty()).then(|| s.to_string())
    }
}

// ───────────────────────────── Ollama stream objects ─────────────────────────────

#[derive(Debug, Default, Deserialize)]
struct RawChunk {
    #[serde(default)]
    message: Option<RawMessage>,
    #[serde(default)]
    done: bool,
    #[serde(default)]
    done_reason: Option<String>,
    #[serde(default)]
    prompt_eval_count: Option<u32>,
    #[serde(default)]
    eval_count: Option<u32>,
    #[serde(default)]
    prompt_eval_cached_count: Option<u32>,
    #[serde(default)]
    error: Option<String>,
}

#[derive(Debug, Default, Deserialize)]
struct RawMessage {
    #[serde(default)]
    content: String,
    #[serde(default)]
    thinking: Option<String>,
    /// Kept loose: one malformed call must not lose the whole line (see `tool_call_from`).
    #[serde(default)]
    tool_calls: Option<Vec<serde_json::Value>>,
}

/// One `tool_calls[]` entry → a `ToolCall` with object arguments. Some models send the arguments as a JSON
/// string (OpenAI style) or leave them out; both are normalized. Entries without a name are dropped.
fn tool_call_from(v: &serde_json::Value) -> Option<ToolCall> {
    let f = v.get("function")?;
    let name = f.get("name")?.as_str()?.trim();
    if name.is_empty() {
        return None;
    }
    let arguments = match f.get("arguments") {
        Some(serde_json::Value::Object(m)) => serde_json::Value::Object(m.clone()),
        Some(serde_json::Value::String(s)) => match serde_json::from_str::<serde_json::Value>(s) {
            Ok(obj @ serde_json::Value::Object(_)) => obj,
            _ => serde_json::json!({}),
        },
        _ => serde_json::json!({}),
    };
    let id = v.get("id").and_then(|i| i.as_str()).filter(|i| !i.is_empty()).map(str::to_string);
    Some(ToolCall { id, function: ToolFunction { name: name.to_string(), arguments } })
}

/// What one NDJSON line of `/api/chat` means.
#[derive(Debug, Clone, PartialEq)]
pub struct ParsedLine {
    pub pieces: Vec<Piece>,
    /// Set on the final object (`done: true`).
    pub done: Option<(EndReason, Option<Usage>)>,
    /// A streamed `{"error": "..."}` (sent instead of further content).
    pub error: Option<String>,
}

pub fn parse_chat_line(line: &str) -> Result<ParsedLine, String> {
    let raw: RawChunk = serde_json::from_str(line).map_err(|e| format!("bad stream line ({e})"))?;
    let mut pieces = Vec::new();
    if let Some(m) = raw.message {
        if m.thinking.as_deref().is_some_and(|t| !t.is_empty()) {
            pieces.push(Piece::Thinking);
        }
        if !m.content.is_empty() {
            pieces.push(Piece::Content(m.content));
        }
        let calls: Vec<ToolCall> = m.tool_calls.iter().flatten().filter_map(tool_call_from).collect();
        if !calls.is_empty() {
            pieces.push(Piece::ToolCalls(calls));
        }
    }
    let done = raw.done.then(|| {
        let reason = match raw.done_reason.as_deref() {
            Some("length") => EndReason::Length,
            _ => EndReason::Stop,
        };
        let usage = match (raw.prompt_eval_count, raw.eval_count) {
            (None, None) => None,
            (p, c) => Some(Usage { prompt: p.unwrap_or(0), completion: c.unwrap_or(0), cached: raw.prompt_eval_cached_count }),
        };
        (reason, usage)
    });
    Ok(ParsedLine { pieces, done, error: raw.error.filter(|e| !e.is_empty()) })
}

// ───────────────────────────── inline tags ─────────────────────────────

/// Tags longer than this are not tags (a stray "[[" in normal text): stop hiding the text.
const MAX_TAG_CHARS: usize = 48;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum TagState {
    Text,
    /// Saw one `[`.
    Open1,
    /// Inside `[[ ... `, with the number of chars seen.
    InTag(usize),
    /// Inside a tag and saw one `]`.
    Close1(usize),
}

/// Incremental `[[...]]` tracker: tells for each char whether it is visible text.
#[derive(Debug, Clone, Copy)]
struct TagScanner {
    state: TagState,
}

impl TagScanner {
    fn new() -> Self {
        Self { state: TagState::Text }
    }

    /// Returns how many visible chars this char produced (a lone `[` becomes visible one char late).
    fn feed(&mut self, c: char) -> usize {
        match (self.state, c) {
            (TagState::Text, '[') => {
                self.state = TagState::Open1;
                0
            }
            (TagState::Text, _) => 1,
            (TagState::Open1, '[') => {
                self.state = TagState::InTag(0);
                0
            }
            (TagState::Open1, _) => {
                self.state = TagState::Text;
                2 // the '[' and this char
            }
            (TagState::InTag(n) | TagState::Close1(n), _) if n >= MAX_TAG_CHARS => {
                self.state = TagState::Text;
                1
            }
            (TagState::InTag(n), ']') => {
                self.state = TagState::Close1(n + 1);
                0
            }
            (TagState::InTag(n), _) => {
                self.state = TagState::InTag(n + 1);
                0
            }
            (TagState::Close1(_), ']') => {
                self.state = TagState::Text;
                0
            }
            (TagState::Close1(n), _) => {
                self.state = TagState::InTag(n + 1);
                0
            }
        }
    }

    fn in_text(&self) -> bool {
        self.state == TagState::Text
    }
}

/// Keeps only the first `[[emo:...]]` tag of a stored reply (so the model keeps seeing the format) and drops
/// every other complete `[[...]]` tag. Extra whitespace left behind is collapsed.
pub fn compact_tags(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut kept_emo = false;
    let mut rest = text;
    while let Some(start) = rest.find("[[") {
        let Some(len) = rest[start + 2..].find("]]") else { break };
        let inner = &rest[start + 2..start + 2 + len];
        if inner.chars().count() > MAX_TAG_CHARS || inner.contains('\n') {
            out.push_str(&rest[..start + 2]);
            rest = &rest[start + 2..];
            continue;
        }
        out.push_str(&rest[..start]);
        let is_emo = inner.trim().to_ascii_lowercase().starts_with("emo");
        if is_emo && !kept_emo {
            kept_emo = true;
            out.push_str(&rest[start..start + 4 + len]);
        }
        rest = &rest[start + 4 + len..];
    }
    out.push_str(rest);
    collapse_spaces(&out)
}

fn collapse_spaces(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut prev_space = false;
    for c in s.chars() {
        let space = c == ' ' || c == '\t';
        if space && prev_space {
            continue;
        }
        prev_space = space;
        out.push(c);
    }
    out.trim().to_string()
}

// ───────────────────────────── soft stop ─────────────────────────────

/// Soft limits for one reply (from the reply mode).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SoftLimit {
    /// Stop after this many complete sentences.
    pub max_sentences: usize,
    /// Or at the first sentence end once this many visible chars were written.
    pub soft_chars: usize,
}

fn is_terminator(c: char) -> bool {
    matches!(c, '.' | '!' | '?' | '؟' | '…' | '。' | '！' | '？')
}

/// Watches the streamed text and decides where to cut it. Sentence ends only count in visible text (not
/// inside `[[tags]]`), and a terminator only ends a sentence when whitespace follows it, so "3.5", "v1.2"
/// and URLs don't count. An ellipsis ("..." / "…") is a pause, not an end. A newline after visible text
/// always ends a sentence.
#[derive(Debug, Clone)]
pub struct ReplyLimiter {
    limit: SoftLimit,
    tags: TagScanner,
    visible_chars: usize,
    /// Visible chars since the last sentence end (a sentence needs some content).
    sentence_chars: usize,
    sentences: usize,
    /// The last visible char was a terminator; the next char decides.
    after_terminator: bool,
    /// The current run of terminators is only dots ("...", "…"), i.e. a pause.
    run_dots: usize,
    run_other: bool,
    stopped: bool,
}

impl ReplyLimiter {
    pub fn new(limit: SoftLimit) -> Self {
        Self {
            limit,
            tags: TagScanner::new(),
            visible_chars: 0,
            sentence_chars: 0,
            sentences: 0,
            after_terminator: false,
            run_dots: 0,
            run_other: false,
            stopped: false,
        }
    }

    #[cfg(test)]
    pub fn visible_chars(&self) -> usize {
        self.visible_chars
    }

    #[cfg(test)]
    pub fn sentences(&self) -> usize {
        self.sentences
    }

    /// Feeds the next delta. Returns `Some(byte_index)` when the reply should end: keep `delta[..byte_index]`
    /// and close the stream. Once stopped, every further call returns `Some(0)`.
    pub fn feed(&mut self, delta: &str) -> Option<usize> {
        if self.stopped {
            return Some(0);
        }
        for (i, c) in delta.char_indices() {
            let visible = self.tags.feed(c);
            if visible == 0 {
                continue; // inside a tag: doesn't break a pending "terminator + space"
            }
            if self.after_terminator {
                if c.is_whitespace() {
                    let ellipsis = !self.run_other && self.run_dots >= 2;
                    if !ellipsis && self.end_sentence() {
                        return Some(i);
                    }
                } else if is_terminator(c) {
                    // "?!", "...": the same run
                    self.track_run(c);
                    self.visible_chars += visible;
                    continue;
                }
                self.after_terminator = false;
            }
            if c == '\n' {
                if self.sentence_chars > 0 && self.end_sentence() {
                    return Some(i);
                }
                continue;
            }
            self.visible_chars += visible;
            if !c.is_whitespace() {
                self.sentence_chars += visible;
            }
            if is_terminator(c) && self.tags.in_text() {
                self.after_terminator = true;
                self.run_dots = 0;
                self.run_other = false;
                self.track_run(c);
            }
        }
        None
    }

    fn track_run(&mut self, c: char) {
        match c {
            '.' => self.run_dots += 1,
            '…' => self.run_dots += 3,
            _ => self.run_other = true,
        }
    }

    /// Records a sentence end; true if the reply should stop here.
    fn end_sentence(&mut self) -> bool {
        self.after_terminator = false;
        if self.sentence_chars == 0 {
            return false;
        }
        self.sentence_chars = 0;
        self.sentences += 1;
        if self.sentences >= self.limit.max_sentences || self.visible_chars >= self.limit.soft_chars {
            self.stopped = true;
        }
        self.stopped
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // ── tool calls ──

    #[test]
    fn tool_calls_are_parsed_and_normalized() {
        let line = r#"{"message":{"role":"assistant","content":"","tool_calls":[
            {"function":{"index":0,"name":"reminder","arguments":{"action":"add","in_minutes":20}}},
            {"id":"call_1","function":{"name":"system_info","arguments":"{}"}},
            {"function":{"name":"memory","arguments":"not json"}},
            {"function":{"arguments":{}}},
            "garbage"
        ]},"done":false}"#;
        let p = parse_chat_line(line).unwrap();
        let Piece::ToolCalls(calls) = &p.pieces[0] else { panic!("{:?}", p.pieces) };
        assert_eq!(calls.len(), 3, "the nameless and garbage entries are dropped");
        assert_eq!(calls[0], ToolCall::new("reminder", serde_json::json!({"action":"add","in_minutes":20})));
        assert_eq!(calls[1].id.as_deref(), Some("call_1"));
        assert_eq!(calls[1].function.arguments, serde_json::json!({}));
        assert_eq!(calls[2].function.arguments, serde_json::json!({}));
        let none = parse_chat_line(r#"{"message":{"content":"hi","tool_calls":[]}}"#).unwrap();
        assert_eq!(none.pieces, vec![Piece::Content("hi".into())]);
    }

    // ── LineSplitter ──

    #[test]
    fn splits_lines_across_arbitrary_chunks() {
        let mut s = LineSplitter::default();
        assert_eq!(s.push(b"{\"a\":1}\n{\"b\""), vec!["{\"a\":1}"]);
        assert_eq!(s.push(b":2}"), Vec::<String>::new());
        assert_eq!(s.push(b"\n\n  \n{\"c\":3}\r\n"), vec!["{\"b\":2}", "{\"c\":3}"]);
        assert_eq!(s.finish(), None);
    }

    #[test]
    fn reassembles_utf8_split_mid_character() {
        let text = "{\"t\":\"سلام\"}\n".as_bytes();
        let mut s = LineSplitter::default();
        let mut out = Vec::new();
        for b in text {
            out.extend(s.push(std::slice::from_ref(b))); // one byte at a time
        }
        assert_eq!(out, vec!["{\"t\":\"سلام\"}"]);
    }

    #[test]
    fn finish_returns_unterminated_tail() {
        let mut s = LineSplitter::default();
        assert!(s.push(b"{\"done\":true}").is_empty());
        assert_eq!(s.finish().as_deref(), Some("{\"done\":true}"));
        assert_eq!(s.finish(), None);
    }

    // ── parse_chat_line ──

    #[test]
    fn parses_content_chunk() {
        let p = parse_chat_line(r#"{"model":"m","message":{"role":"assistant","content":"Hi"},"done":false}"#).unwrap();
        assert_eq!(p.pieces, vec![Piece::Content("Hi".into())]);
        assert_eq!(p.done, None);
        assert_eq!(p.error, None);
    }

    #[test]
    fn thinking_is_reported_but_never_as_content() {
        let p = parse_chat_line(r#"{"message":{"role":"assistant","content":"","thinking":"let me see"},"done":false}"#)
            .unwrap();
        assert_eq!(p.pieces, vec![Piece::Thinking]);
    }

    #[test]
    fn parses_final_object_with_usage() {
        let line = r#"{"model":"m","message":{"role":"assistant","content":""},"done":true,"done_reason":"stop","total_duration":1,"prompt_eval_count":431,"eval_count":28}"#;
        let p = parse_chat_line(line).unwrap();
        assert!(p.pieces.is_empty());
        assert_eq!(p.done, Some((EndReason::Stop, Some(Usage { prompt: 431, completion: 28, cached: None }))));
    }

    #[test]
    fn reads_the_kv_cache_count_when_present() {
        let line = r#"{"done":true,"done_reason":"stop","prompt_eval_count":900,"prompt_eval_cached_count":850,"eval_count":20}"#;
        let p = parse_chat_line(line).unwrap();
        assert_eq!(p.done, Some((EndReason::Stop, Some(Usage { prompt: 900, completion: 20, cached: Some(850) }))));
    }

    #[test]
    fn length_done_reason_maps_to_length() {
        let p = parse_chat_line(r#"{"done":true,"done_reason":"length","eval_count":200}"#).unwrap();
        assert_eq!(p.done, Some((EndReason::Length, Some(Usage { prompt: 0, completion: 200, cached: None }))));
        let p = parse_chat_line(r#"{"done":true,"done_reason":"load"}"#).unwrap();
        assert_eq!(p.done, Some((EndReason::Stop, None)));
    }

    #[test]
    fn parses_streamed_error_and_rejects_garbage() {
        let p = parse_chat_line(r#"{"error":"model runner has unexpectedly stopped"}"#).unwrap();
        assert_eq!(p.error.as_deref(), Some("model runner has unexpectedly stopped"));
        assert!(parse_chat_line("not json").is_err());
        // unknown fields (tool_calls, images, future additions) are ignored
        let p = parse_chat_line(r#"{"message":{"role":"assistant","content":"x","tool_calls":[]},"future":1}"#).unwrap();
        assert_eq!(p.pieces, vec![Piece::Content("x".into())]);
    }

    // ── compact_tags ──

    #[test]
    fn keeps_first_emotion_tag_only() {
        assert_eq!(
            compact_tags("[[emo:smirk]] Took you long enough. [[emo:smile]] Nice work. [[aff:+1]]"),
            "[[emo:smirk]] Took you long enough. Nice work."
        );
        assert_eq!(compact_tags("[[act:wave]] [[emo:happy]] سلام!"), "[[emo:happy]] سلام!");
        assert_eq!(compact_tags("no tags here"), "no tags here");
    }

    #[test]
    fn leaves_broken_or_unclosed_brackets_alone() {
        assert_eq!(compact_tags("array[[0]] and [[ unclosed"), "array and [[ unclosed");
        let long = format!("[[{}]] x", "a".repeat(60));
        assert_eq!(compact_tags(&long), long);
    }

    // ── ReplyLimiter ──

    const CHAT: SoftLimit = SoftLimit { max_sentences: 3, soft_chars: 300 };

    /// Feeds `chunks` and returns the kept text.
    fn run(limit: SoftLimit, chunks: &[&str]) -> (String, bool) {
        let mut l = ReplyLimiter::new(limit);
        let mut kept = String::new();
        for c in chunks {
            if let Some(cut) = l.feed(c) {
                kept.push_str(&c[..cut]);
                return (kept, true);
            }
            kept.push_str(c);
        }
        (kept, false)
    }

    #[test]
    fn stops_after_three_sentences_never_mid_sentence() {
        let (kept, stopped) = run(CHAT, &["One. Two! ", "Three? Four. Five."]);
        assert!(stopped);
        assert_eq!(kept, "One. Two! Three?");
    }

    #[test]
    fn short_reply_is_untouched() {
        let (kept, stopped) = run(CHAT, &["[[emo:smile]] ", "Hey. ", "Nice work."]);
        assert!(!stopped);
        assert_eq!(kept, "[[emo:smile]] Hey. Nice work.");
    }

    #[test]
    fn decimals_abbreviations_and_ellipses_are_not_sentence_ends() {
        let (kept, stopped) = run(CHAT, &["It costs 3.5 dollars... maybe", " v1.2 works?! Yes. Sure. Extra."]);
        assert!(stopped);
        assert_eq!(kept, "It costs 3.5 dollars... maybe v1.2 works?! Yes. Sure.");
    }

    #[test]
    fn persian_question_mark_and_newlines_end_sentences() {
        let (kept, stopped) = run(CHAT, &["سلام\nخوبی؟ ", "من خوبم. ", "تو چی؟"]);
        assert!(stopped);
        assert_eq!(kept, "سلام\nخوبی؟ من خوبم.");
    }

    #[test]
    fn terminators_inside_tags_do_not_count() {
        let (kept, stopped) = run(CHAT, &["[[emo:smile.]] [[aff:+1]] A. [[emo:sad]] B. C. D."]);
        assert!(stopped);
        assert_eq!(kept, "[[emo:smile.]] [[aff:+1]] A. [[emo:sad]] B. C.");
    }

    #[test]
    fn terminator_then_tag_then_space_still_ends_sentence() {
        let mut l = ReplyLimiter::new(SoftLimit { max_sentences: 1, soft_chars: 300 });
        assert_eq!(l.feed("Done.[[aff:+1]]"), None);
        assert_eq!(l.feed(" more"), Some(0));
    }

    #[test]
    fn char_limit_stops_at_next_sentence_end() {
        let limit = SoftLimit { max_sentences: usize::MAX, soft_chars: 20 };
        let (kept, stopped) = run(limit, &["This sentence is longer than twenty chars", " and continues. Next one."]);
        assert!(stopped);
        assert_eq!(kept, "This sentence is longer than twenty chars and continues.");
    }

    #[test]
    fn split_terminator_and_space_across_chunks() {
        let limit = SoftLimit { max_sentences: 1, soft_chars: 300 };
        let (kept, stopped) = run(limit, &["Hello.", " World."]);
        assert!(stopped);
        assert_eq!(kept, "Hello.");
    }

    #[test]
    fn lone_brackets_are_visible_text() {
        let mut l = ReplyLimiter::new(CHAT);
        assert_eq!(l.feed("[x] ok"), None);
        assert_eq!(l.visible_chars(), 6);
    }

    #[test]
    fn empty_lines_and_tag_only_lines_are_not_sentences() {
        let mut l = ReplyLimiter::new(SoftLimit { max_sentences: 1, soft_chars: 300 });
        assert_eq!(l.feed("[[emo:smile]]\n\n"), None);
        assert_eq!(l.sentences(), 0);
        assert_eq!(l.feed("Hi\nmore"), Some(2));
    }

    #[test]
    fn stays_stopped() {
        let mut l = ReplyLimiter::new(SoftLimit { max_sentences: 1, soft_chars: 300 });
        assert_eq!(l.feed("A. B"), Some(2));
        assert_eq!(l.feed("anything"), Some(0));
    }
}
