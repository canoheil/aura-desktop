//! Token counting without a tokenizer (docs/ARCHITECTURE.md, "شمردن توکن در Rust").
//!
//! Ollama has no tokenize endpoint, so prompts are measured with a per-script estimate, then corrected per
//! model: every finished reply reports the real `prompt_eval_count`, and the ratio "real / estimated" is
//! kept as a moving average. Requests are sent with `truncate: false`, so a wrong estimate costs one 400
//! and a retry (and bumps the ratio), never a silently cut system prompt.

use crate::ai::types::Message;
use std::{collections::HashMap, sync::Mutex};

/// Role markers etc. per message in chat templates.
pub const PER_MESSAGE_TOKENS: usize = 5;

/// The ratio stays within this range: a bogus report can't make the budget absurd.
pub const MIN_RATIO: f32 = 0.5;
pub const MAX_RATIO: f32 = 2.0;
/// Weight of a new sample in the moving average.
const ALPHA: f32 = 0.3;
/// Prompts smaller than this (estimated tokens) say little about the ratio.
const MIN_SAMPLE_TOKENS: usize = 64;
/// After a "prompt too long" error the estimate was too low: grow the ratio by this factor.
const TOO_LONG_BUMP: f32 = 1.15;

fn is_arabic_script(c: char) -> bool {
    matches!(c, '\u{0600}'..='\u{06FF}' | '\u{0750}'..='\u{077F}' | '\u{08A0}'..='\u{08FF}' | '\u{FB50}'..='\u{FDFF}' | '\u{FE70}'..='\u{FEFF}')
}

/// Rough token count: ~3.5 chars/token for Latin text, ~1.7 for Persian (worst case among the tokenizers
/// measured in tools/prompt_budget). Mirrored in src/lib/chat/budget.ts.
pub fn estimate_tokens(text: &str) -> usize {
    let (mut arabic, mut other) = (0usize, 0usize);
    for c in text.chars() {
        if is_arabic_script(c) {
            arabic += 1;
        } else {
            other += 1;
        }
    }
    ((arabic as f32 / 1.7) + (other as f32 / 3.5)).ceil() as usize
}

pub fn message_tokens(m: &Message) -> usize {
    estimate_tokens(&m.content) + PER_MESSAGE_TOKENS
}

pub fn messages_tokens(ms: &[Message]) -> usize {
    ms.iter().map(message_tokens).sum()
}

/// An estimate corrected by a model's ratio (rounded up).
pub fn scaled(tokens: usize, ratio: f32) -> usize {
    (tokens as f32 * ratio).ceil() as usize
}

/// Per-model "real / estimated" ratios. Keys: `chat::caps_key` (server + model).
#[derive(Default)]
pub struct Calibrator {
    ratios: Mutex<HashMap<String, f32>>,
}

impl Calibrator {
    pub fn ratio(&self, key: &str) -> f32 {
        self.ratios.lock().ok().and_then(|m| m.get(key).copied()).unwrap_or(1.0)
    }

    /// Learns from one finished request: `estimated` (raw, unscaled) vs Ollama's `prompt_eval_count`.
    /// `cached` is `prompt_eval_cached_count`: when it is missing (older Ollama), the reported count may
    /// exclude the reused KV-cache prefix, so only corrections upwards are trusted. Returns the new ratio.
    pub fn observe(&self, key: &str, estimated: usize, actual: u32, cached: Option<u32>) -> f32 {
        let Ok(mut m) = self.ratios.lock() else { return 1.0 };
        let current = m.get(key).copied().unwrap_or(1.0);
        if estimated < MIN_SAMPLE_TOKENS || actual == 0 {
            return current;
        }
        let sample = (actual as f32 / estimated as f32).clamp(MIN_RATIO, MAX_RATIO);
        if cached.is_none() && sample < current {
            return current;
        }
        let next = if m.contains_key(key) { current + ALPHA * (sample - current) } else { sample };
        let next = next.clamp(MIN_RATIO, MAX_RATIO);
        m.insert(key.to_string(), next);
        next
    }

    /// Ollama refused the prompt as too long: the estimate was low.
    pub fn too_long(&self, key: &str) -> f32 {
        let Ok(mut m) = self.ratios.lock() else { return 1.0 };
        let next = (m.get(key).copied().unwrap_or(1.0) * TOO_LONG_BUMP).clamp(MIN_RATIO, MAX_RATIO);
        m.insert(key.to_string(), next);
        next
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ai::types::Role;

    #[test]
    fn persian_costs_more_tokens_than_english() {
        assert_eq!(estimate_tokens(""), 0);
        let fa = estimate_tokens("سلام، امروز حالت چطوره؟");
        let en = estimate_tokens("Hello, how are you today?");
        assert!(fa > en, "{fa} vs {en}");
        assert_eq!(message_tokens(&Message::new(Role::User, "")), PER_MESSAGE_TOKENS);
    }

    #[test]
    fn scaling_rounds_up() {
        assert_eq!(scaled(100, 1.0), 100);
        assert_eq!(scaled(100, 0.755), 76);
        assert_eq!(scaled(0, 2.0), 0);
    }

    #[test]
    fn first_sample_sets_the_ratio_then_it_moves_smoothly() {
        let c = Calibrator::default();
        assert_eq!(c.ratio("m"), 1.0);
        assert!((c.observe("m", 1000, 800, Some(0)) - 0.8).abs() < 1e-6);
        let r = c.observe("m", 1000, 1000, Some(500));
        assert!((r - 0.86).abs() < 1e-5, "{r}");
        assert_eq!(c.ratio("other"), 1.0, "per model");
    }

    #[test]
    fn small_or_empty_samples_are_ignored() {
        let c = Calibrator::default();
        assert_eq!(c.observe("m", 10, 30, Some(0)), 1.0);
        assert_eq!(c.observe("m", 1000, 0, Some(0)), 1.0);
        assert_eq!(c.ratio("m"), 1.0);
    }

    #[test]
    fn without_a_cached_count_only_upward_corrections_count() {
        let c = Calibrator::default();
        // older Ollama: 300 may be "only the new part of the prompt"
        assert_eq!(c.observe("m", 1000, 300, None), 1.0);
        assert!((c.observe("m", 1000, 1200, None) - 1.2).abs() < 1e-6);
    }

    #[test]
    fn ratio_is_clamped_and_too_long_bumps_it() {
        let c = Calibrator::default();
        assert_eq!(c.observe("m", 100, 10_000, Some(0)), MAX_RATIO);
        assert_eq!(c.too_long("m"), MAX_RATIO);
        let c = Calibrator::default();
        assert!((c.too_long("m") - 1.15).abs() < 1e-6);
        assert_eq!(c.observe("x", 1000, 1, Some(0)), MIN_RATIO);
    }
}
