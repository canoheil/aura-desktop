//! Aura's persona: system prompt blocks, the per-turn context line and the reply mode.
//!
//! The prompt text lives in docs/CHARACTER.md (```` ```text prompt:<name> ```` fences) and is compiled in
//! from there, so the documented prompt, the token counter in tools/prompt_budget and the app can never
//! drift apart. Blocks: `core`, `extended` (num_ctx ≥ 8192), `memory` (facts + summary, phase 4), `custom`
//! (the user's own notes, settings tab "شخصیت") and `turn`.
//! There is no affection/level system: Aura is the same companion from the first message.

mod mood;
mod reply_mode;

pub use mood::{Mood, MoodTracker};
pub use reply_mode::{detect_reply_mode, ReplyMode};

use crate::settings::PersonaSettings;
use chrono::{Datelike, NaiveDateTime, Timelike};
use std::sync::OnceLock;

const CHARACTER_MD: &str = include_str!("../../../docs/CHARACTER.md");

/// `num_ctx` from which the standard (non-compact) prompt is used (docs/ARCHITECTURE.md, "بودجه Context").
pub const STANDARD_CTX: u32 = 8192;

struct Blocks {
    core: String,
    extended: String,
    memory: String,
    custom: String,
    turn: String,
    tools: String,
}

/// A Windows checkout may have CRLF line endings (git core.autocrlf); the fence parsing and the prompt
/// text must not depend on that.
fn normalize_newlines(md: &str) -> String {
    md.replace("\r\n", "\n")
}

/// Body of a ```` ```text prompt:<name> ```` fence.
fn fence(md: &str, name: &str) -> Option<String> {
    let open = format!("```text prompt:{name}\n");
    let start = md.find(&open)? + open.len();
    let len = md[start..].find("```")?;
    Some(md[start..start + len].trim().to_string())
}

fn blocks() -> &'static Blocks {
    static BLOCKS: OnceLock<Blocks> = OnceLock::new();
    BLOCKS.get_or_init(|| {
        let md = normalize_newlines(CHARACTER_MD);
        let md = md.as_str();
        let get = |name: &str| {
            fence(md, name).unwrap_or_else(|| {
                eprintln!("[aura] persona: prompt block `{name}` missing from CHARACTER.md");
                String::new()
            })
        };
        Blocks {
            core: get("core"),
            extended: get("extended"),
            memory: get("memory"),
            custom: get("custom"),
            turn: get("turn"),
            tools: get("tools"),
        }
    })
}

fn fill(template: &str, vars: &[(&str, &str)]) -> String {
    let mut out = template.to_string();
    for (k, v) in vars {
        out = out.replace(&format!("{{{k}}}"), v);
    }
    out
}

fn display_name(persona: &PersonaSettings) -> &str {
    let name = persona.user_name.trim();
    if name.is_empty() {
        "the user"
    } else {
        name
    }
}

/// The `memory` block: what Aura knows about the user (`facts`, one per line) and the summary of the
/// conversation before the messages still sent word for word. Lines without content are left out; `None`
/// when there is nothing at all.
pub fn memory_block(persona: &PersonaSettings, facts: &[&str], summary: &str) -> Option<String> {
    let summary = summary.trim();
    if facts.is_empty() && summary.is_empty() {
        return None;
    }
    let name = display_name(persona);
    let facts_text = facts.iter().map(|f| format!("- {}", f.trim())).collect::<Vec<_>>().join("\n");
    let lines: Vec<&str> = blocks().memory.lines().collect();
    let mut out = Vec::new();
    for (i, line) in lines.iter().enumerate() {
        let heads_facts = lines.get(i + 1).is_some_and(|next| next.contains("{facts}"));
        if line.contains("{facts}") || heads_facts {
            if facts.is_empty() {
                continue;
            }
        } else if line.contains("{summary}") && summary.is_empty() {
            continue;
        }
        // Values last: a "{...}" inside a fact stays as written.
        out.push(fill(line, &[("user_name", name)]).replace("{facts}", &facts_text).replace("{summary}", summary));
    }
    Some(out.join("\n"))
}

/// The system message. Stable across turns (only `num_ctx`, the persona settings, whether tools are
/// offered and — after a memory pass — the memory block change it), so Ollama's KV cache can reuse it.
/// `tools`: the request offers tools (phase 5): adds the `tools` block on how to use them.
pub fn system_prompt(persona: &PersonaSettings, num_ctx: u32, memory: Option<&str>, tools: bool) -> String {
    let b = blocks();
    let name = display_name(persona);
    let mut parts = vec![fill(&b.core, &[("user_name", name)])];
    if num_ctx >= STANDARD_CTX && !b.extended.is_empty() {
        parts.push(fill(&b.extended, &[("user_name", name)]));
    }
    if tools && !b.tools.is_empty() {
        parts.push(fill(&b.tools, &[("user_name", name)]));
    }
    if let Some(m) = memory.map(str::trim).filter(|m| !m.is_empty()) {
        parts.push(m.to_string());
    }
    let notes = persona.notes.trim();
    if !notes.is_empty() && !b.custom.is_empty() {
        // `notes` last: a "{user_name}" typed by the user stays as typed.
        parts.push(fill(&b.custom, &[("user_name", name)]).replace("{notes}", notes));
    }
    // Without a name the template reads "the user": make the possessive read naturally.
    parts.join("\n\n").replace("the user's desktop companion", "a desktop companion")
}

const JALALI_MONTHS: [&str; 12] = [
    "Farvardin", "Ordibehesht", "Khordad", "Tir", "Mordad", "Shahrivar", "Mehr", "Aban", "Azar", "Dey", "Bahman", "Esfand",
];

/// Gregorian → Solar Hijri (arithmetic algorithm; exact for 1900–2100).
pub fn gregorian_to_jalali(gy: i32, gm: u32, gd: u32) -> (i32, u32, u32) {
    const G_D_M: [i64; 12] = [0, 31, 59, 90, 120, 151, 181, 212, 243, 273, 304, 334];
    let (gy, gm, gd) = (i64::from(gy), i64::from(gm.clamp(1, 12)), i64::from(gd));
    let gy2 = if gm > 2 { gy + 1 } else { gy };
    let mut days = 355_666 + 365 * gy + (gy2 + 3) / 4 - (gy2 + 99) / 100 + (gy2 + 399) / 400 + gd + G_D_M[(gm - 1) as usize];
    let mut jy = -1595 + 33 * (days / 12_053);
    days %= 12_053;
    jy += 4 * (days / 1461);
    days %= 1461;
    if days > 365 {
        jy += (days - 1) / 365;
        days = (days - 1) % 365;
    }
    let (jm, jd) = if days < 186 { (1 + days / 31, 1 + days % 31) } else { (7 + (days - 186) / 30, 1 + (days - 186) % 30) };
    (jy as i32, jm as u32, jd as u32)
}

/// Added to the `turn` line when most recent replies ran into the soft stop (docs/ARCHITECTURE.md, "کنترل
/// طول جواب", layer 5).
pub const BRIEF_REMINDER: &str = "(be brief)";

/// The `turn` block, prepended to the newest user message only (time and mood change every turn; keeping
/// them out of the system prompt keeps the KV cache valid).
pub fn turn_line(now: NaiveDateTime, mood: Mood, brief: bool) -> String {
    let (jy, jm, jd) = gregorian_to_jalali(now.year(), now.month(), now.day());
    let weekday = now.format("%A").to_string();
    let datetime = format!("{:04}-{:02}-{:02} {:02}:{:02}", now.year(), now.month(), now.day(), now.hour(), now.minute());
    let jalali = format!("{jd} {} {jy}", JALALI_MONTHS[(jm as usize).clamp(1, 12) - 1]);
    let line = fill(&blocks().turn, &[("weekday", weekday.as_str()), ("local_datetime", datetime.as_str()), ("jalali_date", jalali.as_str()), ("mood", mood.as_str())]);
    if brief {
        format!("{line} {BRIEF_REMINDER}")
    } else {
        line
    }
}

/// A break longer than this (ms) is mentioned on the turn line.
const GAP_NOTE_AFTER_MS: i64 = 3 * 3_600_000;

/// Added to the turn line after a long break, so Aura knows the earlier messages are old ("yesterday we
/// talked about…") instead of treating them as a minute ago.
pub fn gap_note(gap_ms: i64) -> Option<String> {
    if gap_ms < GAP_NOTE_AFTER_MS {
        return None;
    }
    let hours = gap_ms / 3_600_000;
    Some(if hours < 48 { format!("(back after {hours} hours)") } else { format!("(back after {} days)", hours / 24) })
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::NaiveDate;

    fn persona(name: &str) -> PersonaSettings {
        PersonaSettings { user_name: name.into(), ..PersonaSettings::default() }
    }

    #[test]
    fn all_prompt_blocks_exist_in_character_md() {
        let b = blocks();
        assert!(b.core.starts_with("You are Aura, {user_name}'s desktop companion"), "{}", b.core);
        assert!(b.extended.contains("Examples of your voice"));
        assert!(b.custom.contains("{notes}"));
        assert!(b.memory.contains("{facts}") && b.memory.contains("{summary}"));
        assert!(b.turn.contains("{local_datetime}"));
        assert!(b.tools.starts_with("Tools:") && b.tools.contains("in_minutes"));
    }

    #[test]
    fn the_tools_block_comes_only_with_tools_and_before_memory() {
        let p = PersonaSettings { user_name: "Sara".into(), notes: "Call me boss.".into() };
        let block = memory_block(&p, &["Sara has a cat."], "").unwrap();
        let with = system_prompt(&p, 4096, Some(&block), true);
        let (t, m) = (with.find("Tools: use one only when Sara").unwrap(), with.find("About Sara:").unwrap());
        assert!(t < m && m < with.find("Notes from Sara").unwrap(), "{with}");
        assert!(!with.contains('{'), "{with}");
        assert!(!system_prompt(&p, 4096, Some(&block), false).contains("Tools:"));
    }

    #[test]
    fn user_notes_come_last_and_only_when_set() {
        let p = PersonaSettings { user_name: "Sara".into(), notes: "  Call me boss. Use {user_name} rarely.  ".into() };
        let s = system_prompt(&p, 8192, None, false);
        assert!(s.ends_with("Call me boss. Use {user_name} rarely."), "{s}");
        assert!(s.contains("Notes from Sara"));
        assert!(!system_prompt(&persona("Sara"), 8192, None, false).contains("Notes from"));
        let blank = PersonaSettings { notes: " \n ".into(), ..persona("Sara") };
        assert_eq!(system_prompt(&blank, 8192, None, false), system_prompt(&persona("Sara"), 8192, None, false));
    }

    #[test]
    fn aura_is_a_long_time_companion_from_the_first_message() {
        let p = system_prompt(&persona("Sara"), 8192, None, false);
        assert!(p.contains("You've known Sara for a long time"));
        // no leftovers of the removed affection system
        for gone in ["Closeness", "[[aff", "only just met", "emotional distance"] {
            assert!(!p.contains(gone), "{gone:?} in:\n{p}");
        }
    }

    #[test]
    fn system_prompt_fills_every_placeholder() {
        let p = system_prompt(&persona("Sara"), 8192, None, false);
        assert!(p.starts_with("You are Aura, Sara's desktop companion"));
        assert!(p.contains("Examples of your voice"));
        assert!(!p.contains('{'), "unfilled placeholder in:\n{p}");
    }

    #[test]
    fn compact_prompt_drops_extended_below_8k_and_handles_no_name() {
        let p = system_prompt(&persona("  "), 4096, None, false);
        assert!(p.starts_with("You are Aura, a desktop companion"));
        assert!(p.contains("You've known the user for a long time"));
        assert!(!p.contains("Examples of your voice"));
        assert!(p.len() < system_prompt(&persona(""), 8192, None, false).len());
    }

    #[test]
    fn memory_block_leaves_out_empty_parts() {
        let p = persona("Sara");
        assert_eq!(memory_block(&p, &[], "  "), None);
        let both = memory_block(&p, &["Sara has a cat.", "Sara is 30."], "They talked about {jobs}.").unwrap();
        assert_eq!(both, "About Sara:\n- Sara has a cat.\n- Sara is 30.\nEarlier: They talked about {jobs}.");
        assert_eq!(memory_block(&p, &["Sara has a cat."], "").unwrap(), "About Sara:\n- Sara has a cat.");
        assert_eq!(memory_block(&persona(""), &[], "They met.").unwrap(), "Earlier: They met.");
    }

    #[test]
    fn memory_goes_before_the_users_notes() {
        let p = PersonaSettings { user_name: "Sara".into(), notes: "Call me boss.".into() };
        let block = memory_block(&p, &["Sara has a cat."], "").unwrap();
        let s = system_prompt(&p, 8192, Some(&block), false);
        let (m, n) = (s.find("About Sara:").unwrap(), s.find("Notes from Sara").unwrap());
        assert!(s.find("Examples of your voice").unwrap() < m && m < n, "{s}");
        assert_eq!(system_prompt(&p, 8192, Some("  "), false), system_prompt(&p, 8192, None, false));
    }

    #[test]
    fn long_breaks_are_noted() {
        assert_eq!(gap_note(2 * 3_600_000), None);
        assert_eq!(gap_note(-5), None);
        assert_eq!(gap_note(14 * 3_600_000 + 5).as_deref(), Some("(back after 14 hours)"));
        assert_eq!(gap_note(75 * 3_600_000).as_deref(), Some("(back after 3 days)"));
    }

    #[test]
    fn jalali_conversion_matches_known_dates() {
        assert_eq!(gregorian_to_jalali(2026, 11, 25), (1405, 9, 4));
        assert_eq!(gregorian_to_jalali(2024, 3, 20), (1403, 1, 1)); // Nowruz 1403
        assert_eq!(gregorian_to_jalali(2025, 3, 20), (1403, 12, 30)); // leap year end
        assert_eq!(gregorian_to_jalali(2025, 3, 21), (1404, 1, 1));
        assert_eq!(gregorian_to_jalali(2000, 1, 1), (1378, 10, 11));
    }

    #[test]
    fn turn_line_has_both_calendars() {
        let now = NaiveDate::from_ymd_opt(2026, 11, 25).unwrap().and_hms_opt(3, 7, 0).unwrap();
        assert_eq!(turn_line(now, Mood::Neutral, false), "(Wednesday 2026-11-25 03:07 · 4 Azar 1405 · mood: neutral)");
        assert_eq!(turn_line(now, Mood::Sleepy, true), "(Wednesday 2026-11-25 03:07 · 4 Azar 1405 · mood: sleepy) (be brief)");
    }

    #[test]
    fn parsing_does_not_depend_on_line_endings() {
        let lf = "intro\n```text prompt:core\nline one\nline two\n```\nmore\n";
        let crlf = lf.replace('\n', "\r\n");
        assert_eq!(fence(&crlf, "core"), None); // what broke the Windows build
        let md = normalize_newlines(&crlf);
        assert_eq!(md, lf);
        assert_eq!(fence(&md, "core").as_deref(), Some("line one\nline two"));
    }
}
