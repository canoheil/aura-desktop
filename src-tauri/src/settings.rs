//! Persistent user settings (`%APPDATA%\dev.canoheil.aura\settings.json`).

use serde::{Deserialize, Deserializer, Serialize};
use std::{collections::BTreeMap, fs, io, path::Path};

/// Sizes offered in the tray menu.
pub const SCALES: [f64; 4] = [0.75, 1.0, 1.25, 1.5];
pub const MIN_SCALE: f64 = 0.5;
pub const MAX_SCALE: f64 = 2.0;
pub const SETTINGS_VERSION: u32 = 1;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Settings {
    pub version: u32,
    pub scale: f64,
    pub always_on_top: bool,
    /// Window top-left in physical px. `None` = bottom-right of the primary monitor.
    pub position: Option<SavedPosition>,
    pub ai: AiSettings,
    pub persona: PersonaSettings,
    /// Tool permissions (phase 5).
    pub tools: ToolSettings,
    /// The first-run setup (find Ollama, pick or download a model) was finished or skipped. Until then the
    /// settings window opens in setup mode at startup.
    pub first_run_done: bool,
}

/// What the settings window may change (`settings_set`). Window size/position stay with the main window, so
/// a stale copy in the settings window can never move Aura back.
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct SettingsPatch {
    pub ai: Option<AiSettings>,
    pub persona: Option<PersonaSettings>,
    pub tools: Option<ToolSettings>,
    pub first_run_done: Option<bool>,
}

/// What a patch actually changed.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Changes {
    pub any: bool,
    /// Server address or model: the AI status must be checked again.
    pub connection: bool,
    /// `first_run_done` went from false to true.
    pub first_run_completed: bool,
}

/// What Aura may do with a tool (docs/ARCHITECTURE.md "Tool Calling"): run it, ask first (the bubble's
/// yes / always / no), or never.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Permission {
    Auto,
    Confirm,
    Blocked,
}

/// Lenient: an unknown value in a hand-edited file means "ask first" instead of failing the whole file.
impl<'de> Deserialize<'de> for Permission {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        let s = String::deserialize(d)?;
        Ok(match s.trim().to_ascii_lowercase().as_str() {
            "auto" => Self::Auto,
            "blocked" => Self::Blocked,
            _ => Self::Confirm,
        })
    }
}

/// Max entries in `ToolSettings::permissions` (a tool, or later one app of `open`, per entry).
const MAX_PERMISSIONS: usize = 64;
const MAX_PERMISSION_KEY_CHARS: usize = 80;

/// Tool settings (phase 5). Only the user's choices are stored; a tool without an entry has its default
/// permission (`tools::ToolSpec::default`).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct ToolSettings {
    /// Tool name → permission ("همیشه" in the confirm bubble stores `auto`).
    pub permissions: BTreeMap<String, Permission>,
}

impl ToolSettings {
    pub fn sanitized(self) -> Self {
        let permissions = self
            .permissions
            .into_iter()
            .map(|(k, v)| (k.trim().to_string(), v))
            .filter(|(k, _)| !k.is_empty() && k.chars().count() <= MAX_PERMISSION_KEY_CHARS && !k.chars().any(char::is_control))
            .take(MAX_PERMISSIONS)
            .collect();
        Self { permissions }
    }
}

/// Ollama connection + generation settings (docs/AI_PROVIDERS.md, "تنظیمات").
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct AiSettings {
    /// Only "ollama" in v1.
    pub provider: String,
    pub base_url: String,
    /// Empty = pick automatically on the first message (Gemma 4 E2B/E4B preferred) and remember it.
    pub model: String,
    pub num_ctx: u32,
    pub keep_alive: String,
    pub think: bool,
    pub temperature: f32,
    pub reply: ReplySettings,
    /// Max silence while waiting for Ollama (the first request after loading a model is slow).
    pub timeout_secs: u32,
    /// Read from files written before the persona tab existed, then moved to `persona.user_name`.
    #[serde(skip_serializing)]
    pub user_name: String,
}

/// Settings tab "شخصیت" (docs/CHARACTER.md, block `custom`). The prompt itself is fixed.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct PersonaSettings {
    /// What Aura calls the user (empty = no name yet).
    pub user_name: String,
    /// The user's own notes, appended to the system prompt (empty = none).
    pub notes: String,
}

pub const MAX_USER_NAME_CHARS: usize = 40;
pub const MAX_NOTES_CHARS: usize = 1000;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct ReplySettings {
    pub chat: ReplyLimits,
    pub detail: ReplyLimits,
}

/// Soft stop after `soft_sentences` sentences or at the first sentence end past `soft_chars`; `num_predict`
/// is the hard token cap.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct ReplyLimits {
    pub soft_sentences: u32,
    pub soft_chars: u32,
    pub num_predict: u32,
}

pub const PROVIDER_OLLAMA: &str = "ollama";
pub const DEFAULT_KEEP_ALIVE: &str = "30m";
pub const DEFAULT_TEMPERATURE: f32 = 0.8;

impl Default for AiSettings {
    fn default() -> Self {
        Self {
            provider: PROVIDER_OLLAMA.into(),
            base_url: crate::ai::ollama::DEFAULT_BASE_URL.into(),
            model: String::new(),
            num_ctx: 8192,
            keep_alive: DEFAULT_KEEP_ALIVE.into(),
            think: false,
            temperature: DEFAULT_TEMPERATURE,
            reply: ReplySettings::default(),
            timeout_secs: 120,
            user_name: String::new(),
        }
    }
}

impl Default for ReplySettings {
    fn default() -> Self {
        Self {
            chat: ReplyLimits { soft_sentences: 3, soft_chars: 300, num_predict: 200 },
            detail: ReplyLimits { soft_sentences: 0, soft_chars: 1200, num_predict: 600 },
        }
    }
}

impl Default for ReplyLimits {
    fn default() -> Self {
        ReplySettings::default().chat
    }
}

fn clean_text(s: &str, max_chars: usize) -> String {
    s.trim().chars().filter(|c| !c.is_control()).take(max_chars).collect()
}

/// Like `clean_text`, but keeps line breaks (CRLF → LF, at most one empty line in a row).
fn clean_multiline(s: &str, max_chars: usize) -> String {
    let lines: Vec<String> = s.replace("\r\n", "\n").split('\n').map(|l| l.chars().filter(|c| !c.is_control()).collect::<String>().trim_end().to_string()).collect();
    let mut out: Vec<String> = Vec::new();
    for l in lines {
        if l.is_empty() && out.last().is_some_and(|p| p.is_empty()) {
            continue;
        }
        out.push(l);
    }
    out.join("\n").trim().chars().take(max_chars).collect::<String>().trim_end().to_string()
}

impl PersonaSettings {
    pub fn sanitized(self) -> Self {
        Self { user_name: clean_text(&self.user_name, MAX_USER_NAME_CHARS), notes: clean_multiline(&self.notes, MAX_NOTES_CHARS) }
    }
}

impl ReplyLimits {
    /// `soft_sentences == 0` means "no sentence limit".
    fn sanitized(self) -> Self {
        Self {
            soft_sentences: self.soft_sentences.min(50),
            soft_chars: self.soft_chars.clamp(40, 8000),
            num_predict: self.num_predict.clamp(32, 8192),
        }
    }
}

impl AiSettings {
    pub fn sanitized(mut self) -> Self {
        let d = Self::default();
        if self.provider != PROVIDER_OLLAMA {
            self.provider = d.provider;
        }
        // "localhost:11434/api/" → "http://localhost:11434" (empty → the default address).
        self.base_url = crate::ai::ollama::normalize_base_url(&clean_text(&self.base_url, 200));
        self.model = clean_text(&self.model, 200);
        self.num_ctx = self.num_ctx.clamp(2048, 262_144);
        let keep_alive = clean_text(&self.keep_alive, 16);
        self.keep_alive = if !keep_alive.is_empty() && keep_alive.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '.') {
            keep_alive
        } else {
            d.keep_alive
        };
        self.temperature = if self.temperature.is_finite() { self.temperature.clamp(0.0, 2.0) } else { DEFAULT_TEMPERATURE };
        self.reply = ReplySettings { chat: self.reply.chat.sanitized(), detail: self.reply.detail.sanitized() };
        self.timeout_secs = self.timeout_secs.clamp(10, 900);
        self.user_name = clean_text(&self.user_name, MAX_USER_NAME_CHARS);
        self
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct SavedPosition {
    pub x: i32,
    pub y: i32,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            version: SETTINGS_VERSION,
            scale: 1.0,
            always_on_top: true,
            position: None,
            ai: AiSettings::default(),
            persona: PersonaSettings::default(),
            tools: ToolSettings::default(),
            first_run_done: false,
        }
    }
}

impl Settings {
    /// Repairs out-of-range values from hand-edited or older files.
    pub fn sanitized(mut self) -> Self {
        self.scale = if self.scale.is_finite() { self.scale.clamp(MIN_SCALE, MAX_SCALE) } else { 1.0 };
        self.ai = self.ai.sanitized();
        // The name used to live in the AI settings.
        let old_name = std::mem::take(&mut self.ai.user_name);
        if self.persona.user_name.trim().is_empty() {
            self.persona.user_name = old_name;
        }
        self.persona = self.persona.sanitized();
        self.tools = std::mem::take(&mut self.tools).sanitized();
        // Files from before the setup screen existed: a chosen model means Aura was already set up.
        if !self.ai.model.is_empty() {
            self.first_run_done = true;
        }
        self.version = SETTINGS_VERSION;
        self
    }

    /// Applies a patch from the settings window (sanitized) and reports what changed.
    pub fn apply(&mut self, patch: SettingsPatch) -> Changes {
        let before = self.clone();
        if let Some(ai) = patch.ai {
            self.ai = ai;
        }
        if let Some(persona) = patch.persona {
            self.persona = persona;
        }
        if let Some(tools) = patch.tools {
            self.tools = tools;
        }
        if let Some(done) = patch.first_run_done {
            self.first_run_done = done;
        }
        *self = std::mem::take(self).sanitized();
        Changes {
            any: *self != before,
            connection: self.ai.base_url != before.ai.base_url || self.ai.model != before.ai.model,
            first_run_completed: self.first_run_done && !before.first_run_done,
        }
    }

    /// Never fails: a missing or broken file yields defaults (a broken file is kept as `.bad` for inspection).
    pub fn load(path: &Path) -> Self {
        match fs::read_to_string(path) {
            Ok(text) => match serde_json::from_str::<Settings>(&text) {
                Ok(s) => s.sanitized(),
                Err(e) => {
                    eprintln!("[aura] settings: {} is invalid ({e}); using defaults", path.display());
                    let _ = fs::rename(path, path.with_extension("json.bad"));
                    Self::default()
                }
            },
            Err(e) if e.kind() == io::ErrorKind::NotFound => Self::default(),
            Err(e) => {
                eprintln!("[aura] settings: cannot read {} ({e}); using defaults", path.display());
                Self::default()
            }
        }
    }

    /// Atomic write: temp file + rename, so a crash mid-write can't corrupt the settings.
    pub fn save(&self, path: &Path) -> io::Result<()> {
        if let Some(dir) = path.parent() {
            fs::create_dir_all(dir)?;
        }
        let tmp = path.with_extension("json.tmp");
        fs::write(&tmp, serde_json::to_vec_pretty(self)?)?;
        fs::rename(&tmp, path)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    fn temp_dir(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("aura-settings-test-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        dir
    }

    #[test]
    fn missing_file_gives_defaults() {
        let dir = temp_dir("missing");
        assert_eq!(Settings::load(&dir.join("settings.json")), Settings::default());
    }

    #[test]
    fn save_then_load_roundtrips() {
        let dir = temp_dir("roundtrip");
        let path = dir.join("nested").join("settings.json");
        let s = Settings { scale: 1.25, always_on_top: false, position: Some(SavedPosition { x: -640, y: 880 }), ..Settings::default() };
        s.save(&path).unwrap();
        assert_eq!(Settings::load(&path), s);
        assert!(!path.with_extension("json.tmp").exists());
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn partial_and_unknown_fields_are_tolerated() {
        let s: Settings = serde_json::from_str(r#"{"scale":1.5,"futureField":true}"#).unwrap();
        assert_eq!(s.scale, 1.5);
        assert!(s.always_on_top);
        assert_eq!(s.position, None);
    }

    #[test]
    fn out_of_range_scale_is_clamped() {
        let s: Settings = serde_json::from_str(r#"{"scale":9}"#).unwrap();
        assert_eq!(s.sanitized().scale, MAX_SCALE);
        let s: Settings = serde_json::from_str(r#"{"scale":0.01}"#).unwrap();
        assert_eq!(s.sanitized().scale, MIN_SCALE);
    }

    #[test]
    fn corrupt_file_falls_back_and_is_kept_aside() {
        let dir = temp_dir("corrupt");
        fs::create_dir_all(&dir).unwrap();
        let path = dir.join("settings.json");
        fs::write(&path, "{ not json").unwrap();
        assert_eq!(Settings::load(&path), Settings::default());
        assert!(path.with_extension("json.bad").exists());
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn phase1_files_get_ai_defaults() {
        let s: Settings = serde_json::from_str(r#"{"version":1,"scale":1.25,"alwaysOnTop":true,"position":null}"#).unwrap();
        assert_eq!(s.sanitized().ai, AiSettings::default());
    }

    #[test]
    fn ai_settings_roundtrip_in_camel_case() {
        let s = Settings::default();
        let v = serde_json::to_value(&s).unwrap();
        assert_eq!(v["ai"]["baseUrl"], "http://127.0.0.1:11434");
        assert_eq!(v["ai"]["numCtx"], 8192);
        assert_eq!(v["ai"]["reply"]["chat"]["softSentences"], 3);
        let back: Settings = serde_json::from_value(v).unwrap();
        assert_eq!(back, s);
    }

    #[test]
    fn ai_settings_are_sanitized() {
        let s: Settings = serde_json::from_str(
            r#"{"ai":{"provider":"openai","baseUrl":"  ","model":" gemma4:e4b \n","numCtx":10,"keepAlive":"5m; rm -rf",
                "temperature":9,"timeoutSecs":0,"userName":"  Sara  ","reply":{"chat":{"softChars":1,"numPredict":999999}}}}"#,
        )
        .unwrap();
        let s = s.sanitized();
        assert_eq!(s.persona.user_name, "Sara", "moved from the AI settings");
        let ai = s.ai;
        assert_eq!(ai.provider, "ollama");
        assert_eq!(ai.base_url, AiSettings::default().base_url);
        assert_eq!(ai.model, "gemma4:e4b");
        assert_eq!(ai.num_ctx, 2048);
        assert_eq!(ai.keep_alive, "30m");
        assert!((ai.temperature - 2.0).abs() < f32::EPSILON);
        assert_eq!(ai.timeout_secs, 10);
        assert_eq!(ai.user_name, "");
        assert_eq!(ai.reply.chat.soft_chars, 40);
        assert_eq!(ai.reply.chat.num_predict, 8192);
        assert_eq!(ai.reply.chat.soft_sentences, 3, "missing fields keep their defaults");
        assert_eq!(ai.reply.detail, ReplySettings::default().detail);
    }

    #[test]
    fn base_url_is_normalized() {
        let ai = AiSettings { base_url: " localhost:11434/api/ ".into(), ..AiSettings::default() }.sanitized();
        assert_eq!(ai.base_url, "http://localhost:11434");
    }

    #[test]
    fn a_chosen_model_means_setup_was_done() {
        let s: Settings = serde_json::from_str(r#"{"ai":{"model":"gemma4:e2b"}}"#).unwrap();
        assert!(s.sanitized().first_run_done);
        let s: Settings = serde_json::from_str(r#"{"ai":{"model":""}}"#).unwrap();
        assert!(!s.sanitized().first_run_done);
    }

    #[test]
    fn patches_report_what_changed() {
        let mut s = Settings { scale: 1.25, position: Some(SavedPosition { x: 5, y: 6 }), ..Settings::default() };
        assert_eq!(s.apply(SettingsPatch::default()), Changes::default());

        let ai = AiSettings { temperature: 0.5, ..s.ai.clone() };
        let c = s.apply(SettingsPatch { ai: Some(ai), ..SettingsPatch::default() });
        assert_eq!(c, Changes { any: true, connection: false, first_run_completed: false });

        let persona = PersonaSettings { user_name: "  Sara ".into(), notes: "a\r\n\r\n\r\nb\u{7}  ".into() };
        let c = s.apply(SettingsPatch { persona: Some(persona), ..SettingsPatch::default() });
        assert_eq!(c, Changes { any: true, connection: false, first_run_completed: false });
        assert_eq!(s.persona, PersonaSettings { user_name: "Sara".into(), notes: "a\n\nb".into() });

        let ai = AiSettings { model: "gemma4:e4b".into(), num_ctx: 1, ..s.ai.clone() };
        let c = s.apply(SettingsPatch { ai: Some(ai), persona: None, tools: None, first_run_done: Some(true) });
        assert_eq!(c, Changes { any: true, connection: true, first_run_completed: true });
        assert_eq!(s.ai.num_ctx, 2048, "patches are sanitized");
        // Window state is never touched by the settings window.
        assert_eq!((s.scale, s.position), (1.25, Some(SavedPosition { x: 5, y: 6 })));

        let c = s.apply(SettingsPatch { first_run_done: Some(true), ..SettingsPatch::default() });
        assert_eq!(c, Changes::default());
    }

    #[test]
    fn persona_notes_are_capped_and_the_name_is_not_written_twice() {
        let notes = "ب".repeat(MAX_NOTES_CHARS + 50);
        let p = PersonaSettings { user_name: "x".repeat(99), notes }.sanitized();
        assert_eq!((p.user_name.chars().count(), p.notes.chars().count()), (MAX_USER_NAME_CHARS, MAX_NOTES_CHARS));
        let s = Settings { persona: PersonaSettings { user_name: "Sara".into(), notes: String::new() }, ..Settings::default() };
        let v = serde_json::to_value(&s).unwrap();
        assert_eq!(v["persona"]["userName"], "Sara");
        assert!(v["ai"].get("userName").is_none());
        // an old name never overrides a set one
        let s: Settings = serde_json::from_str(r#"{"ai":{"userName":"Old"},"persona":{"userName":"New"}}"#).unwrap();
        assert_eq!(s.sanitized().persona.user_name, "New");
    }

    #[test]
    fn tool_permissions_are_lenient_and_sanitized() {
        let s: Settings = serde_json::from_str(
            r#"{"tools":{"permissions":{"reminder":"blocked","memory":"AUTO","system_info":"ask"," ":"auto"}}}"#,
        )
        .unwrap();
        let s = s.sanitized();
        let p = &s.tools.permissions;
        assert_eq!(p.get("reminder"), Some(&Permission::Blocked));
        assert_eq!(p.get("memory"), Some(&Permission::Auto));
        assert_eq!(p.get("system_info"), Some(&Permission::Confirm), "unknown values ask first");
        assert_eq!(p.len(), 3, "empty names are dropped");
        let v = serde_json::to_value(&s).unwrap();
        assert_eq!(v["tools"]["permissions"]["reminder"], "blocked");
        assert_eq!(Settings::default().tools, ToolSettings::default());
        let mut s = Settings::default();
        let tools = ToolSettings { permissions: [("system_info".to_string(), Permission::Confirm)].into() };
        assert!(s.apply(SettingsPatch { tools: Some(tools.clone()), ..SettingsPatch::default() }).any);
        assert_eq!(s.tools, tools);
    }

    #[test]
    fn menu_scales_are_within_bounds() {
        assert!(SCALES.iter().all(|s| (MIN_SCALE..=MAX_SCALE).contains(s)));
        assert!(SCALES.contains(&Settings::default().scale));
    }
}
