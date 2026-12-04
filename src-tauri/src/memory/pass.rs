//! The memory pass request (docs/ARCHITECTURE.md "دور حافظه"): one background JSON request that extracts
//! new facts from the recent messages and, when messages are leaving the model's window, folds them into
//! the running summary (English, at most 80 words). Pure functions: building the prompt and reading the
//! answer; the runner (`memory::run_pass`) does the I/O.

use super::facts::{Fact, ProposedFact, MAX_FACTS_PER_PASS};
use super::store::StoredMessage;
use crate::ai::types::{Message, Role};
use crate::chat::shorten_reply;
use crate::tokens::{estimate_tokens, PER_MESSAGE_TOKENS};
use chrono::{DateTime, FixedOffset};
use serde::Deserialize;
use serde_json::{json, Value};

/// Hard cap of the pass reply (facts + summary); the schema keeps it compact.
pub const PASS_NUM_PREDICT: u32 = 700;
/// Low temperature: extraction, not creativity.
pub const PASS_TEMPERATURE: f32 = 0.2;
/// Known facts shown to the model (the top ones by `facts::ranked`), so it can skip or correct them.
pub const PASS_KNOWN_FACTS: usize = 40;
/// A single message is shortened to this many tokens in the transcript.
const MESSAGE_TOKENS: usize = 300;
/// Summary length the model is asked for, and the hard cap applied afterwards.
pub const SUMMARY_WORDS: usize = 80;
const SUMMARY_WORDS_HARD: usize = 110;

const SYSTEM: &str = "You keep the long-term memory of Aura, a desktop companion, about her user {name}. \
Read the conversation and reply with JSON only.

\"facts\": things about {name} worth remembering for months: identity (name, age, job, city, family, pets), \
lasting likes and dislikes, important events and plans (with their date), and anything {name} asked Aura to \
remember. Write each fact as one short English sentence about \"{name}\" in the third person, even when the \
conversation is in Persian. Skip small talk, passing moods, Aura's own lines and anything already in Known facts. \
If a known fact changed, add the new version with \"replaces\" set to its number. At most {max_facts} facts; \
an empty list is fine.";

const SYSTEM_SUMMARY: &str = "\n\n\"summary\": the earlier summary updated with the OLDER MESSAGES: what was \
talked about and decided, most important first, in English, past tense, at most {words} words. Mention the day \
when it helps (\"On Nov 24 ...\"). Don't include the RECENT MESSAGES.";

/// What one pass looks at.
pub struct PassInput<'a> {
    /// Name used in facts ("the user" when unknown).
    pub name: &'a str,
    pub known: &'a [&'a Fact],
    pub summary: &'a str,
    /// Leaving the window: folded into the summary (may be empty: facts only).
    pub older: &'a [StoredMessage],
    /// Read for facts only.
    pub recent: &'a [StoredMessage],
    /// Local timezone, for the day lines in the transcript.
    pub tz: FixedOffset,
}

/// `[[...]]` tags removed (emotion and action tags mean nothing to the summary).
pub fn strip_tags(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(start) = rest.find("[[") {
        let Some(len) = rest[start + 2..].find("]]") else { break };
        let inner = &rest[start + 2..start + 2 + len];
        if inner.chars().count() > 40 || inner.contains('\n') {
            out.push_str(&rest[..start + 2]);
            rest = &rest[start + 2..];
            continue;
        }
        out.push_str(&rest[..start]);
        rest = &rest[start + 4 + len..];
    }
    out.push_str(rest);
    out.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// One transcript line: "Name: text" (Aura's reply without tags, long messages shortened).
pub fn transcript_line(m: &StoredMessage, name: &str) -> String {
    let who = match m.entry.role {
        Role::Assistant => "Aura",
        _ => name,
    };
    let text = shorten_reply(&strip_tags(&m.entry.text), MESSAGE_TOKENS);
    format!("{who}: {text}")
}

fn day_of(ts_ms: i64, tz: FixedOffset) -> Option<String> {
    DateTime::from_timestamp_millis(ts_ms).map(|t| t.with_timezone(&tz).format("%a %Y-%m-%d").to_string())
}

/// Lines of a transcript with a "[day]" line whenever the day changes.
fn transcript(messages: &[StoredMessage], name: &str, tz: FixedOffset, last_day: &mut Option<String>) -> Vec<String> {
    let mut out = Vec::with_capacity(messages.len());
    for m in messages {
        let day = day_of(m.entry.ts, tz);
        if day.is_some() && day != *last_day {
            out.push(format!("[{}]", day.as_deref().unwrap_or_default()));
            last_day.clone_from(&day);
        }
        out.push(transcript_line(m, name));
    }
    out
}

/// Tokens a message costs in the transcript (for choosing how many fit).
pub fn transcript_tokens(m: &StoredMessage, name: &str) -> usize {
    estimate_tokens(&transcript_line(m, name)) + 1
}

/// The two messages of the pass request (system instructions, then the material).
pub fn build_messages(input: &PassInput<'_>) -> Vec<Message> {
    let mut system = SYSTEM.replace("{name}", input.name).replace("{max_facts}", &MAX_FACTS_PER_PASS.to_string());
    if !input.older.is_empty() {
        system.push_str(&SYSTEM_SUMMARY.replace("{words}", &SUMMARY_WORDS.to_string()));
    }
    let mut body = String::from("Known facts:\n");
    if input.known.is_empty() {
        body.push_str("(none)\n");
    }
    for f in input.known {
        body.push_str(&format!("[{}] {}\n", f.id, f.text));
    }
    let mut day = None;
    if !input.older.is_empty() {
        let summary = input.summary.trim();
        body.push_str(&format!("\nEarlier summary: {}\n", if summary.is_empty() { "(none)" } else { summary }));
        body.push_str("\nOLDER MESSAGES:\n");
        body.push_str(&transcript(input.older, input.name, input.tz, &mut day).join("\n"));
        body.push('\n');
    }
    if !input.recent.is_empty() {
        body.push_str(if input.older.is_empty() { "\nMESSAGES:\n" } else { "\nRECENT MESSAGES:\n" });
        body.push_str(&transcript(input.recent, input.name, input.tz, &mut day).join("\n"));
        body.push('\n');
    }
    vec![Message::new(Role::System, system), Message::new(Role::User, body.trim_end().to_string())]
}

/// Tokens of the request without any messages (instructions + known facts + summary).
pub fn base_tokens(input: &PassInput<'_>) -> usize {
    let empty = PassInput { older: &[], recent: &[], ..*input };
    let msgs = build_messages(&empty);
    let summary_part = if input.older.is_empty() { 0 } else { estimate_tokens(SYSTEM_SUMMARY) + estimate_tokens(input.summary) + 12 };
    msgs.iter().map(|m| estimate_tokens(&m.content) + PER_MESSAGE_TOKENS).sum::<usize>() + summary_part
}

/// Ollama structured output: the reply must be this JSON object.
pub fn schema(with_summary: bool) -> Value {
    let fact = json!({
        "type": "object",
        "properties": {
            "text": {"type": "string"},
            "category": {"type": "string", "enum": ["identity", "preference", "event", "other"]},
            "importance": {"type": "integer", "minimum": 1, "maximum": 5},
            "replaces": {"type": "integer"}
        },
        "required": ["text", "category", "importance"]
    });
    let mut properties = json!({"facts": {"type": "array", "items": fact}});
    let mut required = vec!["facts"];
    if with_summary {
        properties["summary"] = json!({"type": "string"});
        required.push("summary");
    }
    json!({"type": "object", "properties": properties, "required": required})
}

#[derive(Debug, Default, Clone, PartialEq, Deserialize)]
pub struct PassOutput {
    #[serde(default)]
    pub facts: Vec<ProposedFact>,
    #[serde(default)]
    pub summary: Option<String>,
}

/// Reads the model's answer. Tolerates code fences and text around the object; each fact is read on its
/// own, so one malformed entry doesn't lose the rest.
pub fn parse_output(raw: &str) -> Result<PassOutput, String> {
    let start = raw.find('{').ok_or("no JSON object in the reply")?;
    let end = raw.rfind('}').filter(|&e| e > start).ok_or("unfinished JSON object")?;
    let value: Value = serde_json::from_str(&raw[start..=end]).map_err(|e| format!("bad JSON: {e}"))?;
    let Some(obj) = value.as_object() else { return Err("the reply is not an object".into()) };
    let facts = match obj.get("facts") {
        Some(Value::Array(items)) => items
            .iter()
            .filter_map(|item| match item {
                Value::String(s) => Some(ProposedFact { text: s.clone(), category: String::new(), importance: None, replaces: None }),
                other => serde_json::from_value::<ProposedFact>(other.clone()).ok(),
            })
            .collect(),
        _ => Vec::new(),
    };
    let summary = obj.get("summary").and_then(Value::as_str).map(clean_summary).filter(|s| !s.is_empty());
    Ok(PassOutput { facts, summary })
}

/// Whitespace collapsed; cut at `SUMMARY_WORDS_HARD` words (at a sentence end when there is one).
pub fn clean_summary(s: &str) -> String {
    let words: Vec<&str> = s.split_whitespace().collect();
    if words.len() <= SUMMARY_WORDS_HARD {
        return words.join(" ");
    }
    let cut = words[..SUMMARY_WORDS_HARD].join(" ");
    match cut.rfind(['.', '!', '?']) {
        Some(i) if i > cut.len() / 2 => cut[..=i].to_string(),
        _ => format!("{cut}…"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::chat::HistoryEntry;
    use crate::memory::facts::{Category, FactSource};

    fn msg(id: i64, role: Role, text: &str, ts: i64) -> StoredMessage {
        StoredMessage { id, entry: HistoryEntry { id: format!("m{id}"), role, text: text.into(), ts, partial: false } }
    }

    const DAY: i64 = 86_400_000;
    // 2026-11-24 20:00 UTC
    const T0: i64 = 1_795_550_400_000;

    fn utc() -> FixedOffset {
        FixedOffset::east_opt(0).unwrap()
    }

    #[test]
    fn tags_are_stripped() {
        assert_eq!(strip_tags("[[emo:smirk]] Hm.  [[act:wave]] Fine. [[aff:+1]]"), "Hm. Fine.");
        assert_eq!(strip_tags("a [[not closed"), "a [[not closed");
    }

    #[test]
    fn the_request_has_known_facts_summary_and_both_parts() {
        let known = Fact { id: 7, text: "Kano has a cat.".into(), category: Category::Identity, importance: 4, source: FactSource::Pass, created_at: 0, updated_at: 0 };
        let older = [msg(1, Role::User, "دیروز رفتم کوه", T0), msg(2, Role::Assistant, "[[emo:smile]] Nice!", T0 + 1000)];
        let recent = [msg(3, Role::User, "یادت باشه فردا تولد مامانمه", T0 + DAY)];
        let input = PassInput { name: "Kano", known: &[&known], summary: "They met.", older: &older, recent: &recent, tz: utc() };
        let m = build_messages(&input);
        assert_eq!(m.len(), 2);
        assert!(m[0].content.contains("about her user Kano"));
        assert!(m[0].content.contains("\"summary\""));
        let body = &m[1].content;
        for part in ["[7] Kano has a cat.", "Earlier summary: They met.", "OLDER MESSAGES:", "[Tue 2026-11-24]", "Kano: دیروز رفتم کوه", "Aura: Nice!", "RECENT MESSAGES:", "[Wed 2026-11-25]"] {
            assert!(body.contains(part), "{part:?} missing in:\n{body}");
        }
        assert!(body.find("OLDER").unwrap() < body.find("RECENT").unwrap());
        // facts only: no summary instructions, a single message list
        let input = PassInput { older: &[], ..input };
        let m = build_messages(&input);
        assert!(!m[0].content.contains("\"summary\""));
        assert!(m[1].content.contains("\nMESSAGES:\n") && !m[1].content.contains("Earlier summary"));
        assert!(base_tokens(&input) < estimate_tokens(&m[0].content) + estimate_tokens(&m[1].content) + 2 * PER_MESSAGE_TOKENS);
    }

    #[test]
    fn the_schema_asks_for_a_summary_only_when_folding() {
        assert_eq!(schema(true)["required"], json!(["facts", "summary"]));
        assert_eq!(schema(false)["required"], json!(["facts"]));
        assert!(schema(false)["properties"].get("summary").is_none());
    }

    #[test]
    fn output_is_read_leniently() {
        let raw = "```json\n{\"facts\": [{\"text\": \"Kano's mom has a birthday on Nov 26.\", \"category\": \"event\", \"importance\": 4}, \"Kano hikes.\", 5, {\"category\": \"x\"}], \"summary\": \"  They   talked about hiking. \"}\n```";
        let out = parse_output(raw).unwrap();
        assert_eq!(out.facts.len(), 3, "{:?}", out.facts);
        assert_eq!(out.facts[0].importance, Some(4));
        assert_eq!(out.facts[1].text, "Kano hikes.");
        assert_eq!(out.facts[2].text, "", "kept here, dropped by facts::merge");
        assert_eq!(out.summary.as_deref(), Some("They talked about hiking."));
        assert_eq!(parse_output("{\"facts\": []}").unwrap(), PassOutput::default());
        assert!(parse_output("sorry, no").is_err());
        assert!(parse_output("{\"facts\": [").is_err());
    }

    #[test]
    fn long_summaries_are_cut() {
        let long = "They talked. ".repeat(80);
        let s = clean_summary(&long);
        assert!(s.split_whitespace().count() <= SUMMARY_WORDS_HARD);
        assert!(s.ends_with('.'));
        assert_eq!(clean_summary(" a  b "), "a b");
    }
}
