//! Chat vs detail reply mode (docs/ARCHITECTURE.md, "کنترل طول جواب"): replies are short chat bubbles unless
//! the user explicitly asks for an explanation or step-by-step help.

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReplyMode {
    Chat,
    Detail,
}

/// Lower-case, ZWNJ removed, Arabic ي/ك folded to Persian ی/ک, whitespace collapsed.
fn normalize(text: &str) -> String {
    let mapped: String = text
        .chars()
        .filter(|&c| c != '\u{200c}')
        .map(|c| match c {
            'ي' | 'ى' => 'ی',
            'ك' => 'ک',
            _ => c,
        })
        .collect::<String>()
        .to_lowercase();
    mapped.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Phrases that ask for a longer answer. Plain "چطوری؟" is deliberately absent: it also means "how are you?".
const DETAIL_PHRASES: &[&str] = &[
    // Persian (matched after normalize(): no ZWNJ)
    "توضیح بده",
    "توضیح میدی",
    "توضیح بدی",
    "مفصل",
    "قدم به قدم",
    "مرحله به مرحله",
    "کامل بگو",
    "کامل توضیح",
    "چطور می",
    "چطوری می",
    "چجوری می",
    "چطور باید",
    "چطوری باید",
    "چجوری باید",
    "آموزش بده",
    "یادم بده",
    // English
    "explain",
    "in detail",
    "detailed",
    "step by step",
    "step-by-step",
    "how do i",
    "how can i",
    "how to ",
    "how should i",
    "walk me through",
    "tell me more",
    "teach me",
];

pub fn detect_reply_mode(text: &str) -> ReplyMode {
    let t = normalize(text);
    if DETAIL_PHRASES.iter().any(|p| t.contains(p)) {
        ReplyMode::Detail
    } else {
        ReplyMode::Chat
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn small_talk_is_chat() {
        for t in ["سلام، چطوری؟", "خوبی؟", "hi there", "how are you?", "I finally fixed the bug!", "چه خبر"] {
            assert_eq!(detect_reply_mode(t), ReplyMode::Chat, "{t}");
        }
    }

    #[test]
    fn explicit_requests_are_detail() {
        for t in [
            "میشه توضیح بدی Rust چیه؟",
            "چطور می\u{200c}تونم پایتون نصب کنم؟",
            "قدم به قدم بگو",
            "Explain closures in detail",
            "How do I install Ollama?",
            "چطوري ميتونم", // Arabic ي
        ] {
            assert_eq!(detect_reply_mode(t), ReplyMode::Detail, "{t}");
        }
    }
}
