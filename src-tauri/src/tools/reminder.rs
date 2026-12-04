//! `reminder` tool: add, list and cancel reminders (stored in SQLite, so they survive a restart). When one
//! is due, the background thread in lib.rs shows Aura, she waves, says it in the bubble and a short "ding"
//! plays (`fire_due_reminders`).
//!
//! Times: the model gives `in_minutes` ("in 20 minutes") or `at` (a local clock time). The arithmetic is
//! done here, never by the model — small models are bad at adding minutes to a clock time. Local times are
//! turned into unix ms with the turn's `Clock` (local time and unix time of the same instant), so this file
//! needs no time zone code and is fully testable.

use super::{action_arg, ascii_digits, num_arg, str_arg, ToolCtx, ToolOutput};
use crate::chat::Clock;
use crate::memory::{
    facts::{clean_text, is_mostly_arabic_script, normalize},
    store::{Reminder, Store},
};
use chrono::{DateTime, Duration, NaiveDateTime, NaiveTime};
use serde_json::{json, Value};

pub const MAX_TEXT_CHARS: usize = 200;
/// Pending reminders at most (a runaway model can't fill the database).
pub const MAX_PENDING: usize = 100;
const MAX_LIST: usize = 10;
const MAX_AHEAD_MS: i64 = 366 * 24 * 3_600_000;
/// "in 0 minutes" still waits a moment, so the reply comes before the reminder.
const MIN_DELAY_MS: i64 = 10_000;

pub fn schema() -> Value {
    json!({
        "type": "function",
        "function": {
            "name": "reminder",
            "description": "Set, list or cancel reminders. At the time, Aura reminds the user.",
            "parameters": {
                "type": "object",
                "properties": {
                    "action": { "type": "string", "enum": ["add", "list", "cancel"] },
                    "text": { "type": "string", "description": "add: what to remind, in the user's words. cancel: words of the reminder" },
                    "in_minutes": { "type": "number", "description": "add: minutes from now" },
                    "at": { "type": "string", "description": "add: local time, HH:MM or YYYY-MM-DD HH:MM" },
                    "id": { "type": "integer", "description": "cancel: the reminder's id" }
                },
                "required": ["action"]
            }
        }
    })
}

pub fn run(store: Option<&Store>, args: &Value, ctx: &ToolCtx) -> ToolOutput {
    let Some(store) = store else { return ToolOutput::err("reminders are unavailable right now (no database)") };
    let action = action_arg(args);
    match action.as_deref() {
        Some("add" | "set" | "create") => add(store, args, &ctx.clock),
        // No action but a time: clearly an "add".
        None if args.get("in_minutes").is_some() || args.get("at").is_some() => add(store, args, &ctx.clock),
        Some("list" | "show") => list(store, &ctx.clock),
        Some("cancel" | "delete" | "remove") => cancel(store, args, &ctx.clock),
        _ => ToolOutput::err("action must be add, list or cancel"),
    }
}

/// The bubble's line for a due reminder, in the language the reminder was written in.
pub fn notice_text(text: &str, late: bool) -> String {
    match (is_mostly_arabic_script(text), late) {
        (true, false) => format!("⏰ یادت نره: {text}"),
        (true, true) => format!("⏰ یادت نره (یه کم دیر شد): {text}"),
        (false, false) => format!("⏰ Reminder: {text}"),
        (false, true) => format!("⏰ Reminder (a bit late): {text}"),
    }
}

/// The local time of a unix ms instant.
pub fn local_of(ts_ms: i64, clock: &Clock) -> NaiveDateTime {
    clock.local + Duration::milliseconds(ts_ms - clock.ts_ms)
}

fn describe_time(ts_ms: i64, clock: &Clock) -> String {
    local_of(ts_ms, clock).format("%Y-%m-%d %H:%M (%A)").to_string()
}

/// "20 min", "2 h 5 min", "3 days".
pub fn describe_delay(ms: i64) -> String {
    let minutes = (ms.max(0) + 30_000) / 60_000;
    if ms < 60_000 {
        return format!("{} s", (ms.max(0) + 500) / 1000);
    }
    if minutes < 60 {
        return format!("{minutes} min");
    }
    let (h, m) = (minutes / 60, minutes % 60);
    if h < 48 {
        return if m == 0 { format!("{h} h") } else { format!("{h} h {m} min") };
    }
    format!("{} days", (h + 12) / 24)
}

/// When a reminder is due (unix ms), from `in_minutes` or `at`.
fn due_from(args: &Value, clock: &Clock) -> Result<i64, String> {
    if let Some(minutes) = num_arg(args, "in_minutes") {
        if minutes <= 0.0 {
            return Err("in_minutes must be more than 0".into());
        }
        let ms = (minutes * 60_000.0).round();
        if ms > MAX_AHEAD_MS as f64 {
            return Err("reminders can be at most a year ahead".into());
        }
        return Ok(clock.ts_ms + (ms as i64).max(MIN_DELAY_MS));
    }
    let Some(at) = str_arg(args, "at") else { return Err("give in_minutes or at".into()) };
    let due = parse_at(&at, clock)?;
    let ahead = due - clock.ts_ms;
    if ahead <= 0 {
        return Err(format!("{} has already passed (it is {} now)", describe_time(due, clock), describe_time(clock.ts_ms, clock)));
    }
    if ahead > MAX_AHEAD_MS {
        return Err("reminders can be at most a year ahead".into());
    }
    Ok(due.max(clock.ts_ms + MIN_DELAY_MS))
}

/// `at` → unix ms. A date-time with an offset (RFC 3339) is exact; a local date-time is taken as is; a bare
/// clock time is the next one (today, or tomorrow if it has passed).
fn parse_at(at: &str, clock: &Clock) -> Result<i64, String> {
    let s = ascii_digits(at).trim().to_string();
    if let Ok(dt) = DateTime::parse_from_rfc3339(&s) {
        return Ok(dt.timestamp_millis());
    }
    let s = s.replacen('T', " ", 1);
    let s = s.trim_end_matches('Z').trim();
    let to_ts = |local: NaiveDateTime| clock.ts_ms + (local - clock.local).num_milliseconds();
    for fmt in ["%Y-%m-%d %H:%M:%S", "%Y-%m-%d %H:%M", "%Y/%m/%d %H:%M"] {
        if let Ok(dt) = NaiveDateTime::parse_from_str(s, fmt) {
            return Ok(to_ts(dt));
        }
    }
    let upper = s.to_ascii_uppercase();
    for fmt in ["%H:%M:%S", "%H:%M", "%I:%M %p", "%I:%M%p", "%I %p", "%I%p"] {
        if let Ok(t) = NaiveTime::parse_from_str(&upper, fmt) {
            let mut dt = clock.local.date().and_time(t);
            if dt <= clock.local {
                dt += Duration::days(1);
            }
            return Ok(to_ts(dt));
        }
    }
    Err(format!("can't read the time {at:?}; use HH:MM or YYYY-MM-DD HH:MM"))
}

fn add(store: &Store, args: &Value, clock: &Clock) -> ToolOutput {
    let text = clean_text(&str_arg(args, "text").unwrap_or_default(), MAX_TEXT_CHARS);
    if text.is_empty() {
        return ToolOutput::err("text is required: what should I remind them of?");
    }
    let due = match due_from(args, clock) {
        Ok(d) => d,
        Err(e) => return ToolOutput::err(e),
    };
    match store.pending_reminders(MAX_PENDING) {
        Ok(p) if p.len() >= MAX_PENDING => return ToolOutput::err("too many pending reminders; cancel some first"),
        Ok(_) => {}
        Err(e) => return ToolOutput::err(format!("database error: {e}")),
    }
    match store.add_reminder(&text, due, clock.ts_ms) {
        Ok(r) => ToolOutput::ok(
            json!({ "ok": true, "id": r.id, "text": r.text, "due": describe_time(due, clock), "in": describe_delay(due - clock.ts_ms) }),
            json!({ "action": "add", "id": r.id, "text": r.text, "dueAt": due }),
        ),
        Err(e) => ToolOutput::err(format!("database error: {e}")),
    }
}

fn list(store: &Store, clock: &Clock) -> ToolOutput {
    match store.pending_reminders(MAX_PENDING) {
        Ok(all) => {
            let items: Vec<Value> = all
                .iter()
                .take(MAX_LIST)
                .map(|r| json!({ "id": r.id, "text": r.text, "due": describe_time(r.due_at, clock) }))
                .collect();
            ToolOutput::ok(
                json!({ "ok": true, "count": all.len(), "reminders": items, "now": describe_time(clock.ts_ms, clock) }),
                json!({ "action": "list", "count": all.len() }),
            )
        }
        Err(e) => ToolOutput::err(format!("database error: {e}")),
    }
}

/// How well `query` names reminder `text` (0..1): shared words over the query's words.
fn match_score(query: &str, text: &str) -> f32 {
    let (q, t) = (normalize(query), normalize(text));
    if q.is_empty() || t.is_empty() {
        return 0.0;
    }
    if t.contains(&q) || q.contains(&t) {
        return 1.0;
    }
    let words: Vec<&str> = q.split(' ').filter(|w| w.chars().count() >= 2).collect();
    if words.is_empty() {
        return 0.0;
    }
    let t_words: Vec<&str> = t.split(' ').collect();
    words.iter().filter(|w| t_words.contains(w)).count() as f32 / words.len() as f32
}

fn cancelled(r: &Reminder, clock: &Clock) -> ToolOutput {
    ToolOutput::ok(
        json!({ "ok": true, "cancelled": { "id": r.id, "text": r.text, "due": describe_time(r.due_at, clock) } }),
        json!({ "action": "cancel", "id": r.id, "text": r.text }),
    )
}

fn cancel(store: &Store, args: &Value, clock: &Clock) -> ToolOutput {
    if let Some(id) = num_arg(args, "id") {
        return match store.cancel_reminder(id as i64) {
            Ok(Some(r)) => cancelled(&r, clock),
            Ok(None) => ToolOutput::err(format!("no pending reminder with id {id}; use list to see them")),
            Err(e) => ToolOutput::err(format!("database error: {e}")),
        };
    }
    let Some(query) = str_arg(args, "text") else { return ToolOutput::err("give the id (or the text) of the reminder to cancel") };
    let pending = match store.pending_reminders(MAX_PENDING) {
        Ok(p) => p,
        Err(e) => return ToolOutput::err(format!("database error: {e}")),
    };
    let mut scored: Vec<(f32, &Reminder)> = pending.iter().map(|r| (match_score(&query, &r.text), r)).filter(|(s, _)| *s >= 0.5).collect();
    scored.sort_by(|a, b| b.0.total_cmp(&a.0));
    match scored.as_slice() {
        [] => ToolOutput::err_with(
            "no pending reminder matches",
            json!({ "pending": pending.iter().take(MAX_LIST).map(|r| json!({ "id": r.id, "text": r.text })).collect::<Vec<_>>() }),
        ),
        [(_, r)] => cancel_one(store, r, clock),
        [(best, r), (second, _), ..] if best > second => cancel_one(store, r, clock),
        several => ToolOutput::err_with(
            "several reminders match; cancel by id",
            json!({ "matches": several.iter().map(|(_, r)| json!({ "id": r.id, "text": r.text, "due": describe_time(r.due_at, clock) })).collect::<Vec<_>>() }),
        ),
    }
}

fn cancel_one(store: &Store, r: &Reminder, clock: &Clock) -> ToolOutput {
    match store.cancel_reminder(r.id) {
        Ok(Some(r)) => cancelled(&r, clock),
        Ok(None) => ToolOutput::err("that reminder is no longer pending"),
        Err(e) => ToolOutput::err(format!("database error: {e}")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::NaiveDate;

    /// Wednesday 2026-11-25 14:00 local = 1_000_000_000 ms (any pair works: only differences matter).
    fn clock() -> Clock {
        Clock { local: NaiveDate::from_ymd_opt(2026, 11, 25).unwrap().and_hms_opt(14, 0, 0).unwrap(), ts_ms: 1_000_000_000 }
    }

    fn ctx() -> ToolCtx {
        ToolCtx { clock: clock(), compact: false }
    }

    fn body(out: &ToolOutput) -> Value {
        serde_json::from_str(&out.content).unwrap()
    }

    const MIN: i64 = 60_000;

    #[test]
    fn adds_in_minutes_and_at_a_clock_time() {
        let s = Store::open_in_memory().unwrap();
        let out = run(Some(&s), &json!({"action": "add", "text": "چای رو بردارم", "in_minutes": 20}), &ctx());
        assert!(out.ok, "{}", out.content);
        let b = body(&out);
        assert_eq!(b["due"], "2026-11-25 14:20 (Wednesday)");
        assert_eq!(b["in"], "20 min");
        assert_eq!(out.info["dueAt"], 1_000_000_000 + 20 * MIN);
        assert_eq!(out.info["action"], "add");

        // a clock time that already passed today is tomorrow; Persian digits and strings are fine
        let out = run(Some(&s), &json!({"action": "add", "text": "call mom", "at": "۰۹:۳۰"}), &ctx());
        assert_eq!(body(&out)["due"], "2026-11-26 09:30 (Thursday)");
        let out = run(Some(&s), &json!({"text": "meeting", "at": "2026-11-25T18:30"}), &ctx());
        assert_eq!(body(&out)["due"], "2026-11-25 18:30 (Wednesday)", "no action but a time: add");
        let out = run(Some(&s), &json!({"action": "add", "text": "pm", "at": "6:15 pm"}), &ctx());
        assert_eq!(body(&out)["due"], "2026-11-25 18:15 (Wednesday)");
        let out = run(Some(&s), &json!({"action": "add", "text": "half", "in_minutes": "1.5"}), &ctx());
        assert_eq!(out.info["dueAt"], 1_000_000_000 + 90_000);
        assert_eq!(s.pending_reminders(10).unwrap().len(), 5);
    }

    #[test]
    fn bad_times_and_missing_text_are_explained() {
        let s = Store::open_in_memory().unwrap();
        let err = |args: Value| {
            let out = run(Some(&s), &args, &ctx());
            assert!(!out.ok, "{args}");
            body(&out)["error"].as_str().unwrap().to_string()
        };
        assert!(err(json!({"action": "add", "in_minutes": 5})).contains("text"));
        assert!(err(json!({"action": "add", "text": "x"})).contains("in_minutes or at"));
        assert!(err(json!({"action": "add", "text": "x", "in_minutes": -3})).contains("more than 0"));
        assert!(err(json!({"action": "add", "text": "x", "at": "2026-11-24 10:00"})).contains("already passed"));
        assert!(err(json!({"action": "add", "text": "x", "at": "tomorrow-ish"})).contains("can't read"));
        assert!(err(json!({"action": "add", "text": "x", "in_minutes": 9_999_999})).contains("a year"));
        assert!(err(json!({"action": "dance"})).contains("add, list or cancel"));
        assert!(!run(None, &json!({"action": "list"}), &ctx()).ok, "no database");
        assert!(s.pending_reminders(10).unwrap().is_empty());
    }

    #[test]
    fn lists_and_cancels_by_id_or_words() {
        let s = Store::open_in_memory().unwrap();
        for (text, m) in [("چای رو بردارم", 20), ("call mom", 60), ("call the bank", 90)] {
            run(Some(&s), &json!({"action": "add", "text": text, "in_minutes": m}), &ctx());
        }
        let b = body(&run(Some(&s), &json!({"action": "list"}), &ctx()));
        assert_eq!(b["count"], 3);
        assert_eq!(b["reminders"][0]["text"], "چای رو بردارم");
        let first_id = b["reminders"][0]["id"].as_i64().unwrap();

        let out = run(Some(&s), &json!({"action": "cancel", "id": first_id}), &ctx());
        assert_eq!(body(&out)["cancelled"]["text"], "چای رو بردارم");
        assert!(!run(Some(&s), &json!({"action": "cancel", "id": first_id}), &ctx()).ok, "already cancelled");

        let out = run(Some(&s), &json!({"action": "cancel", "text": "call"}), &ctx());
        assert!(!out.ok && body(&out)["matches"].as_array().unwrap().len() == 2, "{}", out.content);
        let out = run(Some(&s), &json!({"action": "cancel", "text": "Call Mom"}), &ctx());
        assert_eq!(body(&out)["cancelled"]["text"], "call mom");
        let out = run(Some(&s), &json!({"action": "cancel", "text": "dentist"}), &ctx());
        assert_eq!(body(&out)["pending"][0]["text"], "call the bank");
        assert_eq!(s.pending_reminders(10).unwrap().len(), 1);
    }

    #[test]
    fn notices_follow_the_reminders_language() {
        assert_eq!(notice_text("چای رو بردارم", false), "⏰ یادت نره: چای رو بردارم");
        assert_eq!(notice_text("call mom", true), "⏰ Reminder (a bit late): call mom");
    }

    #[test]
    fn delays_read_naturally() {
        assert_eq!(describe_delay(20 * MIN), "20 min");
        assert_eq!(describe_delay(30_000), "30 s");
        assert_eq!(describe_delay(125 * MIN), "2 h 5 min");
        assert_eq!(describe_delay(120 * MIN), "2 h");
        assert_eq!(describe_delay(72 * 60 * MIN), "3 days");
    }
}
