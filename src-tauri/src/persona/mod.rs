//! Aura's persona: system prompt blocks, the per-turn context line and the reply mode.
//!
//! The prompt text lives in docs/CHARACTER.md (```` ```text prompt:<name> ```` fences and the affection-level
//! table) and is compiled in from there, so the documented prompt, the token counter in tools/prompt_budget
//! and the app can never drift apart. Phase 2 uses `core`, `extended` (num_ctx ≥ 8192), `relationship`
//! (fixed at the starting level until the affection system lands in phase 3) and `turn`.

mod reply_mode;

pub use reply_mode::{detect_reply_mode, ReplyMode};

use chrono::{Datelike, NaiveDateTime, Timelike};
use std::sync::OnceLock;

const CHARACTER_MD: &str = include_str!("../../../docs/CHARACTER.md");

/// `num_ctx` from which the standard (non-compact) prompt is used (docs/ARCHITECTURE.md, "بودجه Context").
pub const STANDARD_CTX: u32 = 8192;

/// Affection levels (docs/CHARACTER.md). Phase 2 always uses the starting level (score 15 → Reserved).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Level {
    Reserved,
    Cordial,
    Friendly,
    Close,
    Trusted,
}

impl Level {
    pub const START: Level = Level::Reserved;

    fn name(self) -> &'static str {
        match self {
            Level::Reserved => "Reserved",
            Level::Cordial => "Cordial",
            Level::Friendly => "Friendly",
            Level::Close => "Close",
            Level::Trusted => "Trusted",
        }
    }
}

struct Blocks {
    core: String,
    extended: String,
    relationship: String,
    turn: String,
    levels: Vec<(String, String)>,
}

/// A Windows checkout may have CRLF line endings (git core.autocrlf); the fence/row parsing and the prompt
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

/// Instruction text for a level from the table row `| Reserved | `...` |`.
fn level_row(md: &str, level: &str) -> Option<String> {
    let prefix = format!("| {level} |");
    let line = md.lines().find(|l| l.starts_with(&prefix))?;
    let rest = &line[prefix.len()..];
    let a = rest.find('`')? + 1;
    let b = rest[a..].find('`')?;
    Some(rest[a..a + b].trim().to_string())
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
        let levels = [Level::Reserved, Level::Cordial, Level::Friendly, Level::Close, Level::Trusted]
            .iter()
            .map(|l| (l.name().to_string(), level_row(md, l.name()).unwrap_or_default()))
            .collect();
        Blocks {
            core: get("core"),
            extended: get("extended"),
            relationship: get("relationship"),
            turn: get("turn"),
            levels,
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

/// The system message. Stable across turns (only `num_ctx` and the name change it), so Ollama's KV cache
/// can reuse it.
pub fn system_prompt(user_name: &str, num_ctx: u32, level: Level) -> String {
    let b = blocks();
    let name = user_name.trim();
    let name = if name.is_empty() { "the user" } else { name };
    let instructions = b.levels.iter().find(|(n, _)| n == level.name()).map(|(_, t)| t.as_str()).unwrap_or("");
    let mut parts = vec![fill(&b.core, &[("user_name", name)])];
    if num_ctx >= STANDARD_CTX && !b.extended.is_empty() {
        parts.push(fill(&b.extended, &[("user_name", name)]));
    }
    parts.push(fill(&b.relationship, &[("affection_level_name", level.name()), ("affection_level_instructions", instructions)]));
    // `user_name` may still appear verbatim if the name is "the user": make the possessive read naturally.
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

/// The `turn` block, prepended to the newest user message only (time changes every turn; keeping it out of
/// the system prompt keeps the KV cache valid). Mood is fixed until phase 3.
pub fn turn_line(now: NaiveDateTime) -> String {
    let (jy, jm, jd) = gregorian_to_jalali(now.year(), now.month(), now.day());
    let weekday = now.format("%A").to_string();
    let datetime = format!("{:04}-{:02}-{:02} {:02}:{:02}", now.year(), now.month(), now.day(), now.hour(), now.minute());
    let jalali = format!("{jd} {} {jy}", JALALI_MONTHS[(jm as usize).clamp(1, 12) - 1]);
    fill(&blocks().turn, &[("weekday", weekday.as_str()), ("local_datetime", datetime.as_str()), ("jalali_date", jalali.as_str()), ("mood", "neutral")])
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::NaiveDate;

    #[test]
    fn all_prompt_blocks_exist_in_character_md() {
        let b = blocks();
        assert!(b.core.starts_with("You are Aura, {user_name}'s desktop companion"), "{}", b.core);
        assert!(b.extended.contains("Examples of your voice"));
        assert!(b.relationship.contains("{affection_level_instructions}"));
        assert!(b.turn.contains("{local_datetime}"));
        for (name, text) in &b.levels {
            assert!(text.len() > 20, "level {name} has no instructions");
            assert!(!text.contains('`') && !text.contains('|'));
        }
    }

    #[test]
    fn system_prompt_fills_every_placeholder() {
        let p = system_prompt("Sara", 8192, Level::START);
        assert!(p.starts_with("You are Aura, Sara's desktop companion"));
        assert!(p.contains("Examples of your voice"));
        assert!(p.contains("Closeness: Reserved. You've only just met."));
        assert!(!p.contains('{'), "unfilled placeholder in:\n{p}");
    }

    #[test]
    fn compact_prompt_drops_extended_below_8k_and_handles_no_name() {
        let p = system_prompt("  ", 4096, Level::START);
        assert!(p.starts_with("You are Aura, a desktop companion"));
        assert!(!p.contains("Examples of your voice"));
        assert!(p.len() < system_prompt("", 8192, Level::START).len());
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
        assert_eq!(turn_line(now), "(Wednesday 2026-11-25 03:07 · 4 Azar 1405 · mood: neutral)");
    }

    #[test]
    fn parsing_does_not_depend_on_line_endings() {
        let lf = "intro\n```text prompt:core\nline one\nline two\n```\n| Reserved | `be polite` |\n";
        let crlf = lf.replace('\n', "\r\n");
        assert_eq!(fence(&crlf, "core"), None); // what broke the Windows build
        let md = normalize_newlines(&crlf);
        assert_eq!(md, lf);
        assert_eq!(fence(&md, "core").as_deref(), Some("line one\nline two"));
        assert_eq!(level_row(&md, "Reserved").as_deref(), Some("be polite"));
    }
}
