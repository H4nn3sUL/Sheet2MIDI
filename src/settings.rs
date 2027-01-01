//! Persistent user settings and conversion options.

use serde::{Deserialize, Serialize};
use std::path::PathBuf;

pub const EXPORT_CHOICES: &[&str] = &["wav", "musicxml", "mxl", "mp3", "ogg"];
pub const THEMES: &[&str] = &["midnight", "ivory", "ocean", "forest", "rose"];

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(default, rename_all = "camelCase")]
pub struct Settings {
    /// UI language code (en, de, es, ...).
    pub language: String,
    /// One of THEMES.
    pub theme: String,
    /// Tempo used when a score has no tempo marking.
    pub default_bpm: u32,
    /// If set, replaces every tempo in the score.
    pub override_bpm: Option<u32>,
    /// Semitone transposition applied to all pitches (-24..=24).
    pub transpose: i32,
    /// PDF page selection, e.g. "1-3,5". Empty = all pages.
    pub pdf_pages: String,
    /// Extra exports beside the always-written MIDI file.
    pub exports: Vec<String>,
    /// DPI used when rendering PDF pages.
    pub render_dpi: u32,
    /// Desired staff-line spacing in pixels for OMR.
    pub target_interline: u32,
    /// Crop white margins before recognition.
    pub crop: bool,
    /// Time limit per external step (seconds).
    pub timeout_seconds: u64,
    /// Output folder. Empty = default Output folder.
    pub output_dir: String,
    /// Optional Audiveris folder override.
    pub audiveris_dir: String,
    /// Optional MuseScore executable override.
    pub musescore_exe: String,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            language: "en".into(),
            theme: "midnight".into(),
            default_bpm: 120,
            override_bpm: None,
            transpose: 0,
            pdf_pages: String::new(),
            exports: Vec::new(),
            render_dpi: 300,
            target_interline: 18,
            crop: true,
            timeout_seconds: 600,
            output_dir: String::new(),
            audiveris_dir: String::new(),
            musescore_exe: String::new(),
        }
    }
}

impl Settings {
    pub fn load() -> Self {
        let path = crate::util::config_path();
        let Ok(text) = std::fs::read_to_string(&path) else {
            return Self::default();
        };
        let mut s: Settings = serde_json::from_str(&text).unwrap_or_default();
        s.sanitize();
        s
    }

    pub fn save(&self) {
        let path = crate::util::config_path();
        if let Some(parent) = path.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        if let Ok(json) = serde_json::to_string_pretty(self) {
            let tmp = path.with_extension("json.tmp");
            if std::fs::write(&tmp, json).is_ok() {
                let _ = std::fs::rename(&tmp, &path);
            }
        }
    }

    /// Clamps values into safe ranges and drops unknown export names.
    pub fn sanitize(&mut self) {
        self.default_bpm = self.default_bpm.clamp(20, 400);
        if let Some(b) = self.override_bpm {
            self.override_bpm = Some(b.clamp(20, 400));
        }
        self.transpose = self.transpose.clamp(-24, 24);
        self.render_dpi = self.render_dpi.clamp(100, 600);
        self.target_interline = self.target_interline.clamp(12, 40);
        self.timeout_seconds = self.timeout_seconds.clamp(30, 3600);
        if !THEMES.contains(&self.theme.as_str()) {
            self.theme = "midnight".into();
        }
        if crate::lang::find(&self.language).is_none() {
            self.language = "en".into();
        }
        let mut seen = Vec::new();
        self.exports.retain(|f| {
            let f = f.to_ascii_lowercase();
            EXPORT_CHOICES.contains(&f.as_str()) && !seen.contains(&f) && {
                seen.push(f);
                true
            }
        });
        self.exports = seen;
    }

    /// Absolute output folder (falls back to Documents\Sheet2MIDI).
    pub fn effective_output_dir(&self) -> PathBuf {
        let raw = self.output_dir.trim();
        if raw.is_empty() {
            crate::util::default_output_dir()
        } else {
            let p = PathBuf::from(raw);
            if p.is_absolute() {
                p
            } else {
                crate::util::default_output_dir().join(p)
            }
        }
    }

    pub fn wants(&self, format: &str) -> bool {
        self.exports.iter().any(|f| f.eq_ignore_ascii_case(format))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_are_sane() {
        let s = Settings::default();
        assert_eq!(s.default_bpm, 120);
        assert_eq!(s.render_dpi, 300);
        assert_eq!(s.theme, "midnight");
        assert!(s.exports.is_empty());
        assert_eq!(s.override_bpm, None);
    }

    #[test]
    fn sanitize_clamps_and_filters() {
        let mut s = Settings::default();
        s.default_bpm = 5000;
        s.render_dpi = 5;
        s.transpose = -99;
        s.theme = "nope".into();
        s.language = "xx".into();
        s.exports = vec!["wav".into(), "exe".into(), "WAV".into(), "mp3".into()];
        s.sanitize();
        assert_eq!(s.default_bpm, 400);
        assert_eq!(s.render_dpi, 100);
        assert_eq!(s.transpose, -24);
        assert_eq!(s.theme, "midnight");
        assert_eq!(s.language, "en");
        assert_eq!(s.exports, vec!["wav".to_string(), "mp3".to_string()]);
    }

    #[test]
    fn json_roundtrip_ignores_unknown_fields() {
        let s = Settings {
            default_bpm: 96,
            override_bpm: Some(144),
            transpose: 3,
            exports: vec!["wav".into()],
            ..Default::default()
        };
        let mut v = serde_json::to_value(&s).unwrap();
        v["futureField"] = serde_json::json!(true);
        let back: Settings = serde_json::from_value(v).unwrap();
        assert_eq!(s, back);
        let empty: Settings = serde_json::from_str("{}").unwrap();
        assert_eq!(empty, Settings::default());
    }
}
