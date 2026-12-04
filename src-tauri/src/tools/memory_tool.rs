//! `memory` tool: "یادت باشه…" / "فراموشش کن". Writes straight to the facts the memory pass also keeps
//! (stored as the user's own facts, so a pass never rewrites them). Facts are English, like all facts.

use super::{action_arg, str_arg, ToolCtx, ToolOutput};
use crate::memory::{
    facts::{is_mostly_arabic_script, normalize, same_fact, Category, Fact, FactSource, MAX_FACTS},
    store::Store,
    user_fact_text,
};
use serde_json::{json, Value};

/// A fact the user asked to keep matters more than most a pass finds on its own.
const IMPORTANCE: u8 = 4;
/// Share of the request's words a fact must contain to be the one to forget.
const FORGET_MATCH: f32 = 0.6;
/// Words that say nothing about which fact is meant.
const STOP_WORDS: [&str; 18] =
    ["the", "and", "that", "this", "for", "with", "about", "from", "has", "have", "had", "was", "are", "his", "her", "their", "its", "user"];

pub fn schema() -> Value {
    json!({
        "type": "function",
        "function": {
            "name": "memory",
            "description": "Remember or forget a fact about the user, when they ask you to.",
            "parameters": {
                "type": "object",
                "properties": {
                    "action": { "type": "string", "enum": ["remember", "forget"] },
                    "fact": { "type": "string", "description": "One short English sentence, e.g. \"Sara's mother's birthday is May 2.\"" }
                },
                "required": ["action", "fact"]
            }
        }
    })
}

pub fn run(store: Option<&Store>, args: &Value, ctx: &ToolCtx) -> ToolOutput {
    let Some(store) = store else { return ToolOutput::err("memory is unavailable right now (no database)") };
    let Some(fact) = str_arg(args, "fact").or_else(|| str_arg(args, "text")) else { return ToolOutput::err("fact is required") };
    match action_arg(args).as_deref() {
        Some("remember" | "add" | "save") | None => remember(store, &fact, ctx.clock.ts_ms),
        Some("forget" | "delete" | "remove") => forget(store, &fact),
        _ => ToolOutput::err("action must be remember or forget"),
    }
}

fn remember(store: &Store, fact: &str, now: i64) -> ToolOutput {
    let Some(text) = user_fact_text(fact) else { return ToolOutput::err("fact is empty") };
    if is_mostly_arabic_script(&text) {
        return ToolOutput::err("write the fact in English (facts are stored in English)");
    }
    let known = match store.facts() {
        Ok(f) => f,
        Err(e) => return ToolOutput::err(format!("database error: {e}")),
    };
    if let Some(f) = known.iter().find(|f| same_fact(&f.text, &text)) {
        return ToolOutput::ok(
            json!({ "ok": true, "already_known": f.text }),
            json!({ "action": "remember", "fact": f.text, "new": false }),
        );
    }
    if known.len() >= MAX_FACTS {
        return ToolOutput::err("memory is full; the user can delete facts in Settings → Memory");
    }
    match store.add_fact(&text, Category::Other, IMPORTANCE, FactSource::User, now) {
        Ok(f) => ToolOutput::ok(json!({ "ok": true, "remembered": f.text }), json!({ "action": "remember", "fact": f.text, "new": true })),
        Err(e) => ToolOutput::err(format!("database error: {e}")),
    }
}

/// Share of `query`'s words (3+ letters, no stop words) found in `fact`; 1 for the same fact.
fn score(query: &str, fact: &str) -> f32 {
    if same_fact(query, fact) {
        return 1.0;
    }
    let (q, f) = (normalize(query), normalize(fact));
    let words: Vec<&str> = q.split(' ').filter(|w| w.chars().count() >= 3 && !STOP_WORDS.contains(w)).collect();
    if words.is_empty() {
        return 0.0;
    }
    let f_words: Vec<&str> = f.split(' ').collect();
    // "cats" finds "cat" and the other way round
    let found = words.iter().filter(|w| f_words.iter().any(|fw| fw == *w || fw.trim_end_matches('s') == w.trim_end_matches('s'))).count();
    found as f32 / words.len() as f32
}

fn forget(store: &Store, query: &str) -> ToolOutput {
    let known = match store.facts() {
        Ok(f) => f,
        Err(e) => return ToolOutput::err(format!("database error: {e}")),
    };
    let mut scored: Vec<(f32, &Fact)> = known.iter().map(|f| (score(query, &f.text), f)).filter(|(s, _)| *s > 0.0).collect();
    scored.sort_by(|a, b| b.0.total_cmp(&a.0));
    match scored.first() {
        Some((s, f)) if *s >= FORGET_MATCH && scored.get(1).is_none_or(|(s2, _)| s2 < s) => match store.delete_fact(f.id) {
            Ok(_) => ToolOutput::ok(json!({ "ok": true, "forgot": f.text }), json!({ "action": "forget", "fact": f.text })),
            Err(e) => ToolOutput::err(format!("database error: {e}")),
        },
        _ => {
            let closest: Vec<&str> = scored.iter().take(5).map(|(_, f)| f.text.as_str()).collect();
            ToolOutput::err_with("no single fact matches; ask which one, or use its exact words", json!({ "closest": closest }))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::chat::Clock;
    use chrono::NaiveDate;

    fn ctx() -> ToolCtx {
        ToolCtx { clock: Clock { local: NaiveDate::from_ymd_opt(2026, 11, 25).unwrap().and_hms_opt(14, 0, 0).unwrap(), ts_ms: 7 }, compact: true }
    }

    fn body(out: &ToolOutput) -> Value {
        serde_json::from_str(&out.content).unwrap()
    }

    #[test]
    fn remembers_once_in_english_as_the_users_fact() {
        let s = Store::open_in_memory().unwrap();
        let out = run(Some(&s), &json!({"action": "remember", "fact": "  Sara's mother's birthday is May 2. "}), &ctx());
        assert!(out.ok, "{}", out.content);
        assert_eq!(out.info, json!({"action": "remember", "fact": "Sara's mother's birthday is May 2.", "new": true}));
        let f = &s.facts().unwrap()[0];
        assert_eq!((f.source, f.importance, f.created_at), (FactSource::User, IMPORTANCE, 7));

        let again = run(Some(&s), &json!({"action": "remember", "fact": "sara's mother's birthday is may 2"}), &ctx());
        assert_eq!(again.info["new"], false);
        assert_eq!(s.facts().unwrap().len(), 1);

        let fa = run(Some(&s), &json!({"action": "remember", "fact": "تولد مامانش دوم اردیبهشته"}), &ctx());
        assert!(!fa.ok && body(&fa)["error"].as_str().unwrap().contains("English"));
        assert!(!run(Some(&s), &json!({"action": "remember"}), &ctx()).ok);
        assert!(!run(None, &json!({"action": "remember", "fact": "x"}), &ctx()).ok);
    }

    #[test]
    fn forgets_the_fact_that_clearly_matches() {
        let s = Store::open_in_memory().unwrap();
        for t in ["Sara has two cats.", "Sara works as a nurse.", "Sara works night shifts."] {
            s.add_fact(t, Category::Other, 3, FactSource::Pass, 1).unwrap();
        }
        let out = run(Some(&s), &json!({"action": "forget", "fact": "the cat"}), &ctx());
        assert_eq!(body(&out)["forgot"], "Sara has two cats.", "{}", out.content);
        assert_eq!(out.info["action"], "forget");

        // two facts match "works": nothing is deleted, the model gets the candidates
        let out = run(Some(&s), &json!({"action": "forget", "fact": "Sara works"}), &ctx());
        assert!(!out.ok);
        assert_eq!(body(&out)["closest"].as_array().unwrap().len(), 2);
        assert_eq!(s.facts().unwrap().len(), 2);

        let out = run(Some(&s), &json!({"action": "forget", "fact": "Sara works as a nurse"}), &ctx());
        assert_eq!(body(&out)["forgot"], "Sara works as a nurse.");
        assert!(!run(Some(&s), &json!({"action": "forget", "fact": "dentist appointment"}), &ctx()).ok);
    }
}
