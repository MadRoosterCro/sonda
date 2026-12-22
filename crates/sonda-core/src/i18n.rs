//! Two interface languages: English (default) and Croatian.
//!
//! Strings live next to the code that prints them: `tr("Connected", "Spojeno")`.

use std::sync::atomic::{AtomicU8, Ordering};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Lang {
    En,
    Hr,
}

static LANG: AtomicU8 = AtomicU8::new(0);

pub fn set_lang(lang: Lang) {
    LANG.store(lang as u8, Ordering::Relaxed);
}

pub fn lang() -> Lang {
    if LANG.load(Ordering::Relaxed) == Lang::Hr as u8 {
        Lang::Hr
    } else {
        Lang::En
    }
}

/// Parses "en", "hr", "hr_HR.UTF-8" and similar. Unknown values give `None`.
pub fn parse_lang(s: &str) -> Option<Lang> {
    let s = s.trim().to_ascii_lowercase();
    if s.starts_with("hr") {
        Some(Lang::Hr)
    } else if s.starts_with("en") {
        Some(Lang::En)
    } else {
        None
    }
}

/// Picks the language: explicit choice, then `SONDA_LANG`. English otherwise.
pub fn detect_lang(explicit: Option<&str>) -> Lang {
    explicit
        .and_then(parse_lang)
        .or_else(|| {
            std::env::var("SONDA_LANG")
                .ok()
                .as_deref()
                .and_then(parse_lang)
        })
        .unwrap_or(Lang::En)
}

/// Returns the string for the active language.
pub fn tr(en: &'static str, hr: &'static str) -> &'static str {
    match lang() {
        Lang::En => en,
        Lang::Hr => hr,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_language_codes() {
        assert_eq!(parse_lang("hr"), Some(Lang::Hr));
        assert_eq!(parse_lang("hr_HR.UTF-8"), Some(Lang::Hr));
        assert_eq!(parse_lang("EN"), Some(Lang::En));
        assert_eq!(parse_lang("de"), None);
    }
}
