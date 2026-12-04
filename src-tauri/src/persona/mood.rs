//! Aura's short-term mood (docs/CHARACTER.md, "Mood"): the feeling of her recent replies, fading back to
//! neutral after ~10 minutes, and a little sleepy late at night. Told to the model in the `turn` line and to
//! the main window (resting halo color). Never a relationship score.

use chrono::{NaiveDateTime, Timelike};
use serde::Serialize;

/// How long the feeling of a reply lasts.
pub const MOOD_HOLD_MS: i64 = 10 * 60 * 1000;
/// Local hours (inclusive start, exclusive end) in which Aura is a little sleepy when nothing else is going on.
pub const NIGHT_HOURS: (u32, u32) = (1, 6);

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Mood {
    Neutral,
    Happy,
    Sad,
    Annoyed,
    Sleepy,
}

impl Mood {
    pub fn as_str(self) -> &'static str {
        match self {
            Mood::Neutral => "neutral",
            Mood::Happy => "happy",
            Mood::Sad => "sad",
            Mood::Annoyed => "annoyed",
            Mood::Sleepy => "sleepy",
        }
    }
}

/// The mood an emotion tag leaves behind. `neutral` and `thinking` leave none (the previous feeling just
/// fades on its own); unknown words are ignored.
pub fn mood_of_emotion(emotion: &str) -> Option<Mood> {
    match emotion.trim().to_ascii_lowercase().as_str() {
        "smile" | "happy" | "smirk" | "wink" | "surprised" | "shy" => Some(Mood::Happy),
        "sad" => Some(Mood::Sad),
        "annoyed" => Some(Mood::Annoyed),
        "sleepy" => Some(Mood::Sleepy),
        _ => None,
    }
}

/// Emotion words of a reply in order, read as leniently as the UI parser: `[[emo:smile]]`, `[emo: Smile]`,
/// `[[smile]]`.
pub fn emotions_in(text: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut rest = text;
    while let Some(open) = rest.find('[') {
        let after = rest[open..].trim_start_matches('[');
        let Some(close) = after.find(']') else { break };
        let inner = after[..close].trim().to_ascii_lowercase();
        if !inner.contains('\n') && inner.chars().count() <= 48 {
            match inner.split_once(':') {
                Some((kind, value)) if kind.trim() == "emo" && !value.trim().is_empty() => out.push(value.trim().to_string()),
                None if mood_of_emotion(&inner).is_some() || inner == "neutral" || inner == "thinking" => out.push(inner.clone()),
                _ => {}
            }
        }
        rest = &after[close..];
    }
    out
}

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct MoodTracker {
    /// The last feeling a reply left, and when (unix ms).
    last: Option<(Mood, i64)>,
}

impl MoodTracker {
    /// After a reply: its last mood-bearing emotion (the feeling she ended on) becomes the mood.
    pub fn observe_reply(&mut self, reply: &str, ts_ms: i64) {
        if let Some(mood) = emotions_in(reply).iter().rev().find_map(|e| mood_of_emotion(e.as_str())) {
            self.last = Some((mood, ts_ms));
        }
    }

    pub fn current(&self, local: NaiveDateTime, ts_ms: i64) -> Mood {
        match self.last {
            Some((mood, at)) if ts_ms.saturating_sub(at) < MOOD_HOLD_MS => mood,
            _ if (NIGHT_HOURS.0..NIGHT_HOURS.1).contains(&local.hour()) => Mood::Sleepy,
            _ => Mood::Neutral,
        }
    }

    pub fn reset(&mut self) {
        self.last = None;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::NaiveDate;

    fn at(h: u32, m: u32) -> NaiveDateTime {
        NaiveDate::from_ymd_opt(2026, 11, 25).unwrap().and_hms_opt(h, m, 0).unwrap()
    }

    #[test]
    fn reads_tags_leniently_and_in_order() {
        assert_eq!(emotions_in("[[emo:smirk]] Hm. [[emo:smile]] Fine. [[act:wave]]"), vec!["smirk", "smile"]);
        assert_eq!(emotions_in("[emo: Sad ] oh. [[Annoyed]] [1] [[emo:]]"), vec!["sad", "annoyed"]);
        assert!(emotions_in("no tags at all").is_empty());
    }

    #[test]
    fn mood_follows_the_last_feeling_and_fades() {
        let mut t = MoodTracker::default();
        let t0 = 1_000_000;
        assert_eq!(t.current(at(14, 0), t0), Mood::Neutral);
        t.observe_reply("[[emo:sad]] معلومه. [[emo:smile]] ولی درست می‌شه.", t0);
        assert_eq!(t.current(at(14, 0), t0), Mood::Happy);
        // a neutral reply doesn't wipe the feeling at once
        t.observe_reply("[[emo:neutral]] باشه.", t0 + 1000);
        assert_eq!(t.current(at(14, 1), t0 + 60_000), Mood::Happy);
        t.observe_reply("[[emo:annoyed]] Again?", t0 + 120_000);
        assert_eq!(t.current(at(14, 2), t0 + 120_000), Mood::Annoyed);
        assert_eq!(t.current(at(14, 13), t0 + 120_000 + MOOD_HOLD_MS), Mood::Neutral);
    }

    #[test]
    fn late_night_is_sleepy_unless_something_happened() {
        let mut t = MoodTracker::default();
        assert_eq!(t.current(at(0, 59), 0), Mood::Neutral);
        assert_eq!(t.current(at(1, 0), 0), Mood::Sleepy);
        assert_eq!(t.current(at(5, 59), 0), Mood::Sleepy);
        assert_eq!(t.current(at(6, 0), 0), Mood::Neutral);
        t.observe_reply("[[emo:happy]] yay", 0);
        assert_eq!(t.current(at(3, 0), 1000), Mood::Happy);
        t.reset();
        assert_eq!(t.current(at(3, 0), 1000), Mood::Sleepy);
    }

    #[test]
    fn serializes_lowercase() {
        assert_eq!(serde_json::to_value(Mood::Sleepy).unwrap(), serde_json::json!("sleepy"));
        assert_eq!(Mood::Annoyed.as_str(), "annoyed");
    }
}
