//! Persistent user settings (`%APPDATA%\dev.canoheil.aura\settings.json`).

use serde::{Deserialize, Serialize};
use std::{fs, io, path::Path};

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
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct SavedPosition {
    pub x: i32,
    pub y: i32,
}

impl Default for Settings {
    fn default() -> Self {
        Self { version: SETTINGS_VERSION, scale: 1.0, always_on_top: true, position: None }
    }
}

impl Settings {
    /// Repairs out-of-range values from hand-edited or older files.
    pub fn sanitized(mut self) -> Self {
        self.scale = if self.scale.is_finite() { self.scale.clamp(MIN_SCALE, MAX_SCALE) } else { 1.0 };
        self.version = SETTINGS_VERSION;
        self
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
    fn menu_scales_are_within_bounds() {
        assert!(SCALES.iter().all(|s| (MIN_SCALE..=MAX_SCALE).contains(s)));
        assert!(SCALES.contains(&Settings::default().scale));
    }
}
