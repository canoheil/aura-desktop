//! Facts: short lasting sentences about the user ("Kano has a cat named Mochi."), always in English
//! (docs/ARCHITECTURE.md "حافظه"). Cleaning and merging of what a memory pass proposes, and the choice of
//! facts that go into the prompt.

use serde::{Deserialize, Serialize};

/// Longest fact kept (chars); longer ones are cut at a word.
pub const MAX_FACT_CHARS: usize = 240;
/// A memory pass adds or changes at most this many facts per round.
pub const MAX_FACTS_PER_PASS: usize = 8;
/// Stored facts at most; beyond this a pass stops adding (the user can delete old ones in the memory tab).
pub const MAX_FACTS: usize = 300;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Category {
    Identity,
    Preference,
    Event,
    Other,
}

impl Category {
    pub fn parse(s: &str) -> Self {
        match s.trim().to_ascii_lowercase().as_str() {
            "identity" => Self::Identity,
            "preference" => Self::Preference,
            "event" => Self::Event,
            _ => Self::Other,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Identity => "identity",
            Self::Preference => "preference",
            Self::Event => "event",
            Self::Other => "other",
        }
    }
}

/// Who wrote the fact: a memory pass, or the user (edited in the memory tab). A pass never rewrites the
/// user's own wording.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum FactSource {
    Pass,
    User,
}

impl FactSource {
    pub fn parse(s: &str) -> Self {
        if s == "user" {
            Self::User
        } else {
            Self::Pass
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Pass => "pass",
            Self::User => "user",
        }
    }
}

/// Serialized for the memory tab (src/lib/ipc/memory.ts).
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Fact {
    pub id: i64,
    pub text: String,
    pub category: Category,
    /// 1..5
    pub importance: u8,
    pub source: FactSource,
    /// Unix ms.
    pub created_at: i64,
    pub updated_at: i64,
}

/// One fact proposed by a memory pass (raw model output).
#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct ProposedFact {
    #[serde(default)]
    pub text: String,
    #[serde(default)]
    pub category: String,
    #[serde(default)]
    pub importance: Option<i64>,
    /// Id of a known fact this one corrects or updates.
    #[serde(default)]
    pub replaces: Option<i64>,
}

fn is_arabic_script(c: char) -> bool {
    matches!(c as u32, 0x0600..=0x06FF | 0x0750..=0x077F | 0x08A0..=0x08FF | 0xFB50..=0xFDFF | 0xFE70..=0xFEFF)
}

/// Mostly Persian/Arabic letters (facts must be English; a stray name in Persian script is fine).
pub fn is_mostly_arabic_script(s: &str) -> bool {
    let letters: Vec<char> = s.chars().filter(|c| c.is_alphabetic()).collect();
    if letters.is_empty() {
        return false;
    }
    letters.iter().filter(|&&c| is_arabic_script(c)).count() * 2 > letters.len()
}

/// Collapses whitespace, cuts long text at a word (with "…"). Empty = not a usable fact.
pub fn clean_text(s: &str, max_chars: usize) -> String {
    let collapsed = s.split_whitespace().collect::<Vec<_>>().join(" ");
    let collapsed = collapsed.trim_matches(|c: char| c == '-' || c == '•' || c == '*' || c.is_whitespace()).to_string();
    if collapsed.chars().count() <= max_chars {
        return collapsed;
    }
    let mut out = String::new();
    for word in collapsed.split(' ') {
        if out.chars().count() + word.chars().count() + 1 > max_chars.saturating_sub(1) {
            break;
        }
        if !out.is_empty() {
            out.push(' ');
        }
        out.push_str(word);
    }
    if out.is_empty() {
        out = collapsed.chars().take(max_chars.saturating_sub(1)).collect();
    }
    format!("{out}…")
}

/// For duplicate checks: lowercase letters and digits only.
pub fn normalize(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut space = false;
    for c in s.chars().flat_map(char::to_lowercase) {
        if c.is_alphanumeric() {
            if space && !out.is_empty() {
                out.push(' ');
            }
            out.push(c);
            space = false;
        } else {
            space = true;
        }
    }
    out
}

/// `a` says the same as `b` (equal, or one contains the other and is not trivially short).
pub fn same_fact(a: &str, b: &str) -> bool {
    let (a, b) = (normalize(a), normalize(b));
    if a.is_empty() || b.is_empty() {
        return a == b;
    }
    if a == b {
        return true;
    }
    let (short, long) = if a.len() <= b.len() { (&a, &b) } else { (&b, &a) };
    short.len() >= 12 && long.contains(short.as_str())
}

/// What a pass will write: new facts, and changes to known ones (by id).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Merge {
    pub inserts: Vec<super::store::FactDraft>,
    pub updates: Vec<(i64, super::store::FactDraft)>,
    /// Dropped proposals, for the log.
    pub skipped: Vec<(String, &'static str)>,
}

/// Cleans the proposals and merges them with the known facts: drops empty, non-English and duplicate
/// ones; `replaces` an existing pass-written fact updates it (the user's own facts are never rewritten:
/// the proposal is then added only if it says something new).
pub fn merge(known: &[Fact], proposed: &[ProposedFact]) -> Merge {
    use super::store::FactDraft;
    let mut out = Merge::default();
    let mut room = MAX_FACTS.saturating_sub(known.len());
    for p in proposed {
        if out.inserts.len() + out.updates.len() >= MAX_FACTS_PER_PASS {
            out.skipped.push((p.text.clone(), "too many in one pass"));
            continue;
        }
        let text = clean_text(&p.text, MAX_FACT_CHARS);
        if normalize(&text).chars().count() < 4 {
            out.skipped.push((p.text.clone(), "empty"));
            continue;
        }
        if is_mostly_arabic_script(&text) {
            out.skipped.push((text, "not English"));
            continue;
        }
        let draft = FactDraft { text: text.clone(), category: Category::parse(&p.category), importance: p.importance.unwrap_or(3).clamp(1, 5) as u8 };
        let target = p.replaces.and_then(|id| known.iter().find(|f| f.id == id));
        let duplicate_of_new = out.inserts.iter().map(|d| d.text.as_str()).chain(out.updates.iter().map(|(_, d)| d.text.as_str())).any(|t| same_fact(t, &text));
        if duplicate_of_new {
            out.skipped.push((text, "duplicate"));
            continue;
        }
        match target {
            Some(f) if normalize(&f.text) == normalize(&text) => out.skipped.push((text, "unchanged")),
            Some(f) if f.source == FactSource::Pass => {
                // Don't let an update turn into a copy of another known fact.
                if known.iter().any(|k| k.id != f.id && same_fact(&k.text, &text)) {
                    out.skipped.push((text, "duplicate"));
                } else {
                    out.updates.push((f.id, draft));
                }
            }
            _ => {
                if known.iter().any(|k| same_fact(&k.text, &text)) {
                    out.skipped.push((text, "duplicate"));
                } else if room == 0 {
                    out.skipped.push((text, "memory full"));
                } else {
                    room -= 1;
                    out.inserts.push(draft);
                }
            }
        }
    }
    out
}

/// Prompt order: identity facts first, then by importance, newer first among equals.
pub fn ranked(facts: &[Fact]) -> Vec<&Fact> {
    let mut v: Vec<&Fact> = facts.iter().collect();
    v.sort_by(|a, b| {
        let ka = (a.category != Category::Identity, std::cmp::Reverse(a.importance), std::cmp::Reverse(a.updated_at), a.id);
        let kb = (b.category != Category::Identity, std::cmp::Reverse(b.importance), std::cmp::Reverse(b.updated_at), b.id);
        ka.cmp(&kb)
    });
    v
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fact(id: i64, text: &str, category: Category, importance: u8, source: FactSource, updated_at: i64) -> Fact {
        Fact { id, text: text.into(), category, importance, source, created_at: updated_at, updated_at }
    }

    fn prop(text: &str, replaces: Option<i64>) -> ProposedFact {
        ProposedFact { text: text.into(), category: "preference".into(), importance: Some(3), replaces }
    }

    #[test]
    fn text_is_cleaned_and_cut_at_a_word() {
        assert_eq!(clean_text("  - Kano   likes\ttea. ", 100), "Kano likes tea.");
        let long = "word ".repeat(100);
        let c = clean_text(&long, 30);
        assert!(c.ends_with('…') && c.chars().count() <= 30, "{c}");
        assert!(!c.contains("wor…"));
    }

    #[test]
    fn persian_facts_are_detected() {
        assert!(is_mostly_arabic_script("کانو گربه داره"));
        assert!(!is_mostly_arabic_script("Kano (کانو) has a cat named Mochi."));
        assert!(!is_mostly_arabic_script("1234"));
    }

    #[test]
    fn duplicates_are_found_loosely() {
        assert!(same_fact("Kano likes tea.", "kano likes TEA"));
        assert!(same_fact("Kano has a cat", "Kano has a cat named Mochi."));
        // too short to judge by containment
        assert!(!same_fact("Kano is 28", "Kano is 28 years old and lives in Tehran"));
        assert!(!same_fact("Kano likes tea.", "Kano likes coffee."));
    }

    #[test]
    fn merge_adds_updates_and_skips() {
        let known = vec![
            fact(1, "Kano lives in Tehran.", Category::Identity, 4, FactSource::Pass, 1),
            fact(2, "Kano likes green tea.", Category::Preference, 2, FactSource::User, 1),
        ];
        let m = merge(
            &known,
            &[
                prop("Kano moved to Frankfurt.", Some(1)),
                prop("Kano likes black tea.", Some(2)), // user's own fact: added as new, not rewritten
                prop("kano likes green tea", None),     // duplicate
                prop("کانو برنامه‌نویسه", None),        // not English
                prop("  ", None),
                prop("Kano has a cat named Mochi.", Some(99)), // unknown id: new fact
                prop("Kano has a cat named Mochi!", None),     // duplicate of a new one
            ],
        );
        assert_eq!(m.updates.len(), 1);
        assert_eq!(m.updates[0].0, 1);
        assert_eq!(m.updates[0].1.text, "Kano moved to Frankfurt.");
        assert_eq!(m.inserts.iter().map(|d| d.text.as_str()).collect::<Vec<_>>(), ["Kano likes black tea.", "Kano has a cat named Mochi."]);
        assert_eq!(m.skipped.len(), 4);
    }

    #[test]
    fn merge_limits_one_pass_and_the_total() {
        let many: Vec<_> = (0..20).map(|i| prop(&format!("Kano fact number {i} is here."), None)).collect();
        assert_eq!(merge(&[], &many).inserts.len(), MAX_FACTS_PER_PASS);
        let full: Vec<_> = (0..MAX_FACTS as i64).map(|i| fact(i, &format!("Known thing {i} about Kano."), Category::Other, 1, FactSource::Pass, 1)).collect();
        let m = merge(&full, &[prop("Kano plays the violin.", None)]);
        assert!(m.inserts.is_empty());
        assert_eq!(m.skipped[0].1, "memory full");
    }

    #[test]
    fn importance_and_category_are_sanitized() {
        let m = merge(&[], &[ProposedFact { text: "Kano is a nurse.".into(), category: "IDENTITY".into(), importance: Some(9), replaces: None }]);
        assert_eq!((m.inserts[0].category, m.inserts[0].importance), (Category::Identity, 5));
        let m = merge(&[], &[ProposedFact { text: "Kano went to Paris.".into(), category: "trip".into(), importance: None, replaces: None }]);
        assert_eq!((m.inserts[0].category, m.inserts[0].importance), (Category::Other, 3));
    }

    #[test]
    fn identity_comes_first_then_importance_then_newest() {
        let facts = vec![
            fact(1, "a", Category::Preference, 5, FactSource::Pass, 1),
            fact(2, "b", Category::Identity, 1, FactSource::Pass, 1),
            fact(3, "c", Category::Event, 3, FactSource::Pass, 5),
            fact(4, "d", Category::Other, 3, FactSource::Pass, 9),
        ];
        assert_eq!(ranked(&facts).iter().map(|f| f.id).collect::<Vec<_>>(), [2, 1, 4, 3]);
    }
}
