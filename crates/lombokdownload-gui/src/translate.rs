//! UI translations for the desktop app, embedded as Fluent resources.
//!
//! The GUI keeps its own `gui.ftl` per language (the core crate ships engine
//! event strings, not window labels) but reuses the same language list and
//! `en` fallback strategy as [`lombokdownload_core::i18n::I18n`].

use fluent_bundle::{FluentArgs, FluentBundle, FluentResource, FluentValue};
use unic_langid::LanguageIdentifier;

use lombokdownload_core::i18n::AVAILABLE_LANGUAGES;

/// All languages shipped with the app (same set as the engine).
pub const GUI_LANGUAGES: [&str; 12] = AVAILABLE_LANGUAGES;

struct LangBundle {
    bundle: FluentBundle<FluentResource>,
}

fn embedded_resource(lang: &str) -> &'static str {
    match lang {
        "ar" => include_str!("../locales/gui/ar.ftl"),
        "de" => include_str!("../locales/gui/de.ftl"),
        "en" => include_str!("../locales/gui/en.ftl"),
        "es" => include_str!("../locales/gui/es.ftl"),
        "fr" => include_str!("../locales/gui/fr.ftl"),
        "hi" => include_str!("../locales/gui/hi.ftl"),
        "id" => include_str!("../locales/gui/id.ftl"),
        "ja" => include_str!("../locales/gui/ja.ftl"),
        "ko" => include_str!("../locales/gui/ko.ftl"),
        "pt" => include_str!("../locales/gui/pt.ftl"),
        "ru" => include_str!("../locales/gui/ru.ftl"),
        "zh-Hans" => include_str!("../locales/gui/zh-Hans.ftl"),
        other => unreachable!("unknown GUI language {other:?} passed to embedded_resource"),
    }
}

fn load_bundle(lang: &str) -> LangBundle {
    let source = embedded_resource(lang);
    let resource =
        FluentResource::try_new(source.to_string()).expect("embedded Fluent resource must parse");
    let langid: LanguageIdentifier = lang
        .parse()
        .unwrap_or_else(|_| "en".parse().expect("the en language id parses"));
    let mut bundle = FluentBundle::new(vec![langid]);
    bundle.set_use_isolating(false);
    bundle
        .add_resource(resource)
        .expect("embedded Fluent resource must be error-free");
    LangBundle { bundle }
}

/// Translator bound to one language with automatic `en` fallback.
pub struct GuiI18n {
    // Kept for API parity with the core `I18n` (asserted by the tests) and
    // needed once egui grows full RTL layout support; not read elsewhere yet.
    #[allow(dead_code)]
    lang: String,
    primary: LangBundle,
    fallback: LangBundle,
}

impl GuiI18n {
    /// Builds a translator for `lang`. Unknown languages fall back to `en`.
    pub fn new(lang: &str) -> Self {
        let requested = lombokdownload_core::i18n::normalize(lang);
        let langid: LanguageIdentifier = requested
            .parse()
            .unwrap_or_else(|_| "en".parse().expect("the en language id parses"));
        let primary = if GUI_LANGUAGES.contains(&requested.as_str()) {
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
    #[allow(dead_code)]
    pub fn lang(&self) -> &str {
        &self.lang
    }

    /// Translates `msg_id` with optional `$var` bindings; unknown ids return
    /// the bare id (never panics).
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_language_translates_every_core_label() {
        const LABELS: [&str; 23] = [
            "add-download",
            "url-hint",
            "settings",
            "output-dir",
            "connections",
            "concurrent-files",
            "rate-limit",
            "rate-limit-hint",
            "allow-private-network",
            "apply-restart-engine",
            "open-folder",
            "clear-finished",
            "st-queued",
            "st-running",
            "st-paused",
            "st-completed",
            "st-failed",
            "status-bar",
            "invalid-url",
            "language",
            "pause",
            "resume",
            "retry",
        ];
        for lang in GUI_LANGUAGES {
            let i18n = GuiI18n::new(lang);
            for label in LABELS {
                let text = i18n.t_plain(label);
                assert_ne!(text, label, "label {label} missing in {lang}");
            }
        }
    }

    #[test]
    fn variables_are_interpolated() {
        let i18n = GuiI18n::new("en");
        let text = i18n.t(
            "status-bar",
            &[
                ("active", "1"),
                ("done", "2"),
                ("failed", "0"),
                ("speed", "10 MB"),
            ],
        );
        assert!(text.contains("1 active"));
        assert!(text.contains("10 MB/s"));
    }

    #[test]
    fn unknown_language_falls_back_to_en() {
        let i18n = GuiI18n::new("xx-YY");
        assert_eq!(i18n.lang(), "en");
        assert_eq!(i18n.t_plain("pause"), "Pause");
    }

    #[test]
    fn base_language_matching_like_core() {
        // `normalize` maps pt-BR to pt, so the pt bundle is used.
        let i18n = GuiI18n::new("pt-BR");
        assert_eq!(i18n.lang(), "pt");
    }
}
