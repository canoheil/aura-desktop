//! Keyword router for compact mode (docs/ARCHITECTURE.md "روتر ابزار"): with a small context every tool
//! schema costs prompt tokens, so a request only carries the tools whose keywords appear in the message.
//! A false match costs a few tokens (the model still decides); a miss means the tool isn't offered, so the
//! lists err on the generous side. Persian and English.

use super::{MEMORY, REMINDER, SYSTEM_INFO};

const REMINDER_WORDS: &[&str] = &[
    "یادم بنداز",
    "یادم بندازی",
    "یادم بیار",
    "یادآوری",
    "یادآور",
    "یاداوری",
    "تایمر",
    "آلارم",
    "زنگ بزن بهم",
    "دقیقه دیگه",
    "ساعت دیگه",
    "دقیقه بعد",
    "remind",
    "reminder",
    "timer",
    "alarm",
];

const MEMORY_WORDS: &[&str] = &[
    "یادت باشه",
    "یادت بمونه",
    "یادت نره",
    "به خاطر بسپار",
    "بخاطر بسپار",
    "فراموش کن",
    "فراموشش کن",
    "یادت بره",
    "از حافظه",
    "remember",
    "forget",
    "don't forget",
];

const SYSTEM_WORDS: &[&str] = &[
    "سیستمم",
    "سیستم",
    "کامپیوتر",
    "لپ تاپ",
    "لپتاپ",
    "رم",
    "باتری",
    "شارژ",
    "سی پی یو",
    "پردازنده",
    "هارد",
    "دیسک",
    "فضای خالی",
    "system",
    "computer",
    "laptop",
    "cpu",
    "ram",
    "memory usage",
    "battery",
    "disk",
    "storage",
];

/// Lowercase, Arabic → Persian letters, ZWNJ and runs of spaces → one space, so "یادآوری"، "یاد‌آوری" and
/// "يادآوري" look the same. Padded with spaces so words can be matched whole.
fn normalize(text: &str) -> String {
    let mut out = String::from(" ");
    for c in text.chars().flat_map(char::to_lowercase) {
        let c = match c {
            'ي' | 'ى' => 'ی',
            'ك' => 'ک',
            'أ' | 'إ' => 'ا',
            '\u{200c}' | '\u{200f}' | '\u{200e}' => ' ',
            c if c.is_whitespace() => ' ',
            // Punctuation splits words like a space does ("RAM?" → "ram").
            c if !c.is_alphanumeric() && c != '\'' => ' ',
            c => c,
        };
        if c == ' ' && out.ends_with(' ') {
            continue;
        }
        out.push(c);
    }
    if !out.ends_with(' ') {
        out.push(' ');
    }
    out
}

/// Short keywords must be whole words ("program" is not "ram", "رمز" is not "رم"); longer ones may start a
/// word ("سیستمم", "یادآوری‌هام", "reminders").
fn has(text: &str, word: &str) -> bool {
    let w = normalize(word);
    let w = w.trim();
    let short = if w.is_ascii() { w.len() <= 4 } else { w.chars().count() <= 3 };
    if short {
        text.contains(&format!(" {w} ")) || (w.is_ascii() && text.contains(&format!(" {w}s ")))
    } else {
        text.contains(&format!(" {w}"))
    }
}

/// The tools the message seems to need.
pub fn route(text: &str) -> Vec<&'static str> {
    let t = normalize(text);
    let mut out = Vec::new();
    for (name, words) in [(REMINDER, REMINDER_WORDS), (MEMORY, MEMORY_WORDS), (SYSTEM_INFO, SYSTEM_WORDS)] {
        if words.iter().any(|w| has(&t, w)) {
            out.push(name);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_tools_in_persian_and_english() {
        assert_eq!(route("Aura، ۲۰ دقیقه دیگه یادم بنداز چای رو بردارم"), [REMINDER]);
        assert_eq!(route("یادآوری‌هامو نشون بده"), [REMINDER]);
        assert_eq!(route("يادآوري فردا رو لغو کن"), [REMINDER], "Arabic letters");
        assert_eq!(route("Remind me to call mom at 18:30"), [REMINDER]);
        assert_eq!(route("یادت باشه تولد مامانم ۱۲ اردیبهشته"), [MEMORY]);
        assert_eq!(route("اون قضیه‌ی گربه رو فراموشش کن"), [MEMORY]);
        assert_eq!(route("please remember that I hate mornings"), [MEMORY]);
        assert_eq!(route("سیستمم چطوره؟"), [SYSTEM_INFO]);
        assert_eq!(route("how much RAM am I using?"), [SYSTEM_INFO]);
        assert_eq!(route("باتری لپ‌تاپم چقدره"), [SYSTEM_INFO]);
    }

    #[test]
    fn ordinary_chat_needs_no_tools() {
        for text in ["سلام خوبی؟", "امروز خیلی خسته‌م", "I finally fixed the bug!", "this program is great", "یه چای بخورم؟", "dramatic"] {
            assert!(route(text).is_empty(), "{text:?} → {:?}", route(text));
        }
    }
}
