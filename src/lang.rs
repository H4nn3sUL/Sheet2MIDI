//! Interface translations.
//!
//! 18 languages are supported. The 63 labels shared with the previous release
//! are translated in every language; labels introduced in 2.0 are translated
//! to German and fall back to English elsewhere.

include!("lang_data.rs");

/// Returns the canonical language code if `code` is supported.
pub fn find(code: &str) -> Option<&'static str> {
    let code = code.trim();
    LANGUAGES
        .iter()
        .find(|(c, _)| c.eq_ignore_ascii_case(code))
        .map(|(c, _)| *c)
}

/// Native display name of a language, e.g. "Deutsch".
pub fn native_name(code: &str) -> &'static str {
    LANGUAGES
        .iter()
        .find(|(c, _)| c.eq_ignore_ascii_case(code))
        .map(|(_, name)| *name)
        .unwrap_or("English")
}

/// Translates an English UI label; unknown labels and missing translations
/// return the English source unchanged.
pub fn t<'a>(code: &str, key: &'a str) -> &'a str {
    if code.eq_ignore_ascii_case("en") {
        return key;
    }
    let Some(index) = KEYS.iter().position(|k| *k == key) else {
        return key;
    };
    let Some((_, entries)) = TRANSLATIONS.iter().find(|(c, _)| c.eq_ignore_ascii_case(code)) else {
        return key;
    };
    match entries.get(index) {
        Some(value) if !value.is_empty() => value,
        _ => key,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_language_has_all_keys() {
        assert_eq!(LANGUAGES.len(), 18);
        assert_eq!(LANGUAGES[0], ("en", "English"));
        for (code, name) in LANGUAGES {
            assert!(!name.is_empty(), "{code} has a native name");
            if *code == "en" {
                continue;
            }
            let (_, entries) = TRANSLATIONS
                .iter()
                .find(|(c, _)| c == code)
                .unwrap_or_else(|| panic!("missing translations for {code}"));
            assert_eq!(entries.len(), KEYS.len(), "{code} entry count");
        }
    }

    #[test]
    fn legacy_keys_translated_everywhere() {
        // The first 63 keys come from the v1 locale data and are complete.
        for (code, entries) in TRANSLATIONS {
            for (i, value) in entries.iter().take(63).enumerate() {
                assert!(!value.is_empty(), "{code} missing legacy key '{}'", KEYS[i]);
            }
        }
    }

    #[test]
    fn translates_and_falls_back() {
        assert_eq!(find("de"), Some("de"));
        assert_eq!(find("DE"), Some("de"));
        assert_eq!(find("xx"), None);
        assert_eq!(native_name("ja"), "日本語");
        assert_eq!(native_name("unknown"), "English");
        assert_eq!(t("en", "Settings"), "Settings");
        assert_eq!(t("de", "Settings"), "Einstellungen");
        assert_eq!(t("de", "Install Audiveris"), "Audiveris installieren");
        // New labels without a translation fall back to English.
        assert_eq!(t("es", "Install Audiveris"), "Install Audiveris");
        // Unknown labels stay as-is.
        assert_eq!(t("de", "Some brand new label"), "Some brand new label");
        assert_eq!(t("zz", "Settings"), "Settings");
    }
}
