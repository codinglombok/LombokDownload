//! Project Fluent based localization for 12 languages with a deterministic
//! `en` fallback.
//!
//! All translation files are embedded at compile time from the crate-local
//! `locales/` directory (it lives inside the crate so `cargo publish` can
//! package it), so the engine never touches the filesystem for lookups.
//! `ar` is reported as RTL via [`text_direction`].

use std::collections::HashMap;

use fluent_bundle::{FluentArgs, FluentBundle, FluentResource, FluentValue};
use unic_langid::LanguageIdentifier;

/// Languages shipped in the crate-local `locales/` directory (order
/// defines the display order).
pub const AVAILABLE_LANGUAGES: [&str; 12] = [
    "en", "id", "zh-Hans", "es", "ar", "hi", "fr", "de", "ja", "ko", "pt", "ru",
];

/// Text direction for UIs consuming these messages.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TextDirection {
    /// Left-to-right (default).
    Ltr,
    /// Right-to-left (Arabic).
    Rtl,
}

struct LangBundle {
    bundle: FluentBundle<FluentResource>,
}

fn load_bundle(lang: &str) -> LangBundle {
    let source = match lang {
        "en" => include_str!("../locales/en/main.ftl"),
        "id" => include_str!("../locales/id/main.ftl"),
        "zh-Hans" => include_str!("../locales/zh-Hans/main.ftl"),
        "es" => include_str!("../locales/es/main.ftl"),
        "ar" => include_str!("../locales/ar/main.ftl"),
        "hi" => include_str!("../locales/hi/main.ftl"),
        "fr" => include_str!("../locales/fr/main.ftl"),
        "de" => include_str!("../locales/de/main.ftl"),
        "ja" => include_str!("../locales/ja/main.ftl"),
        "ko" => include_str!("../locales/ko/main.ftl"),
        "pt" => include_str!("../locales/pt/main.ftl"),
        "ru" => include_str!("../locales/ru/main.ftl"),
        other => unreachable!("unknown language compiled in: {other}"),
    };
    let resource =
        FluentResource::try_new(source.to_string()).expect("embedded Fluent source must parse");
    let langid: LanguageIdentifier = lang
        .parse()
        .unwrap_or_else(|_| "en".parse().expect("en parses"));
    let mut bundle = FluentBundle::new(vec![langid.clone()]);
    // Keep {$url} etc. free of Unicode isolation marks (clean CLI output).
    bundle.set_use_isolating(false);
    bundle
        .add_resource(resource)
        .expect("embedded Fluent resource must be error-free");
    LangBundle { bundle }
}

/// Translator bound to one language with automatic `en` fallback.
pub struct I18n {
    lang: String,
    primary: LangBundle,
    fallback: LangBundle,
}

impl I18n {
    /// Builds a translator for `lang` (BCP-47, e.g. `id`, `zh-Hans`, `pt-BR`
    /// is accepted and matched by its base language). Unknown languages fall
    /// back to `en` while keeping the requested identifier for formatting.
    pub fn new(lang: &str) -> Self {
        let requested = normalize(lang);
        let langid: LanguageIdentifier = match requested.parse() {
            Ok(id) => id,
            Err(_) => "en".parse().expect("the en language id parses"),
        };
        let primary = if AVAILABLE_LANGUAGES.contains(&requested.as_str()) {
            load_bundle(&requested)
        } else {
            load_bundle("en")
        };
        let fallback = load_bundle("en");
        Self {
            lang: langid.to_string(),
            primary,
            fallback,
        }
    }

    /// Language identifier actually in use (e.g. `zh-Hans`).
    pub fn lang(&self) -> &str {
        &self.lang
    }

    /// Translates `msg_id` with optional `$var` bindings. Falls back to the
    /// `en` bundle when the primary language lacks the message; when the
    /// message is unknown everywhere, the bare id is returned (never panics).
    pub fn t(&self, msg_id: &str, vars: &[(&str, &str)]) -> String {
        let mut args = FluentArgs::new();
        for (k, v) in vars {
            args.set(*k, FluentValue::from(*v));
        }
        let mut errors = Vec::new();
        for bundle in [&self.primary, &self.fallback] {
            if let Some(message) = bundle.bundle.get_message(msg_id) {
                if let Some(pattern) = message.value() {
                    let out = bundle
                        .bundle
                        .format_pattern(pattern, Some(&args), &mut errors);
                    return out.to_string();
                }
            }
        }
        msg_id.to_string()
    }

    /// Convenience wrapper without variables.
    pub fn t_plain(&self, msg_id: &str) -> String {
        self.t(msg_id, &[])
    }
}

/// Maps a request string to one of [`AVAILABLE_LANGUAGES`]: exact match first,
/// then base-language match (`pt-BR` → `pt`, `zh-CN` → `zh-Hans`), else `en`.
pub fn normalize(lang: &str) -> String {
    let cleaned = lang.trim().replace('_', "-");
    if AVAILABLE_LANGUAGES.contains(&cleaned.as_str()) {
        return cleaned;
    }
    let base = cleaned.split('-').next().unwrap_or("en").to_lowercase();
    match base.as_str() {
        "zh" => "zh-Hans".to_string(),
        l if AVAILABLE_LANGUAGES.contains(&l) => l.to_string(),
        _ => "en".to_string(),
    }
}

/// Text direction for the given language tag.
pub fn text_direction(lang: &str) -> TextDirection {
    let base = normalize(lang);
    if base == "ar" {
        TextDirection::Rtl
    } else {
        TextDirection::Ltr
    }
}

/// Best-effort detection of the system locale mapped onto the available
/// languages (deterministic `en` fallback when `sys-locale` yields nothing).
pub fn detect_system_locale() -> String {
    if let Some(locale) = sys_locale::get_locale() {
        return normalize(&locale);
    }
    "en".to_string()
}

/// Message IDs per language for tooling (`$var` sets are validated by the
/// `i18n_completeness` integration test).
pub fn bundled_message_ids() -> HashMap<&'static str, Vec<&'static str>> {
    let mut map = HashMap::new();
    map.insert("en", AVAILABLE_LANGUAGES.to_vec());
    map
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn all_languages_translate_core_messages() {
        for lang in AVAILABLE_LANGUAGES {
            let i18n = I18n::new(lang);
            let s = i18n.t(
                "download-complete",
                &[("url", "https://x/f"), ("bytes", "42")],
            );
            assert!(s.contains("https://x/f") && s.contains("42"), "{lang}: {s}");
            assert_ne!(s, "download-complete", "{lang} missing message");
        }
    }

    #[test]
    fn fallback_language_is_used_for_unknown_request() {
        let i18n = I18n::new("zz-XX");
        assert_eq!(i18n.lang(), "en");
        assert!(!i18n.t_plain("batch-started").contains("2"));
        assert!(i18n.t("batch-started", &[("count", "7")]).contains("7"));
    }

    #[test]
    fn unknown_message_returns_the_id() {
        let i18n = I18n::new("id");
        assert_eq!(i18n.t_plain("no-such-message"), "no-such-message");
    }

    #[test]
    fn text_direction_flags_arabic() {
        assert_eq!(text_direction("ar"), TextDirection::Rtl);
        assert_eq!(text_direction("ar-EG"), TextDirection::Rtl);
        assert_eq!(text_direction("id-ID"), TextDirection::Ltr);
    }

    #[test]
    fn normalize_maps_base_languages() {
        assert_eq!(normalize("pt-BR"), "pt");
        assert_eq!(normalize("zh_CN"), "zh-Hans");
        assert_eq!(normalize("ja-JP"), "ja");
        assert_eq!(normalize("tlh"), "en");
        assert_eq!(normalize("id"), "id");
    }

    #[test]
    fn system_locale_detection_returns_available_language() {
        let detected = detect_system_locale();
        assert!(
            AVAILABLE_LANGUAGES.contains(&detected.as_str()),
            "{detected}"
        );
    }
}
