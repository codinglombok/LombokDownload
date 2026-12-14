//! Stage 4 acceptance gate: 100% message-ID and `$variable` parity between
//! every language and `en`, for both the Fluent files (core/CLI) and the
//! WebExtension `_locales` catalogs.

use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;

use lombokdownload_core::i18n::{text_direction, I18n, TextDirection, AVAILABLE_LANGUAGES};
use lombokdownload_core::DownloadError;
use serde_json::Value;

fn repo_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..")
}

/// Fluent catalogs live inside the core crate (crate-local so `cargo
/// publish` packages them); the WebExtension `_locales` stay at the
/// repository root.
fn core_locales() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("locales")
}

/// Parses `msg-id = value` pairs from a Fluent file (values may span lines
/// only when indented; our generated files use single lines).
fn parse_ftl(content: &str) -> BTreeMap<String, String> {
    let mut out = BTreeMap::new();
    for line in content.lines() {
        let line = line.trim_start();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        if let Some((id, value)) = line.split_once(" = ") {
            out.insert(id.trim().to_string(), value.trim().to_string());
        }
    }
    out
}

fn vars_of(value: &str) -> BTreeSet<String> {
    value
        .match_indices('$')
        .filter_map(|(i, _)| {
            let rest = &value[i + 1..];
            let end = rest
                .find(|c: char| !(c.is_ascii_alphanumeric() || c == '_'))
                .unwrap_or(rest.len());
            let name = &rest[..end];
            (!name.is_empty()).then(|| name.to_string())
        })
        .collect()
}

/// Fluent: every language must expose exactly the `en` message set with the
/// same variable names per message.
#[test]
fn fluent_message_ids_and_variables_match_english() {
    let en = parse_ftl(
        &std::fs::read_to_string(core_locales().join("en/main.ftl")).expect("en ftl"),
    );
    assert!(!en.is_empty());
    for lang in AVAILABLE_LANGUAGES {
        let content = std::fs::read_to_string(core_locales().join(format!("{lang}/main.ftl")))
            .unwrap_or_else(|e| panic!("{lang}: {e}"));
        let messages = parse_ftl(&content);
        let ids_en: BTreeSet<_> = en.keys().collect();
        let ids_lang: BTreeSet<_> = messages.keys().collect();
        assert_eq!(ids_en, ids_lang, "{lang}: message ID mismatch");
        for (id, value) in &messages {
            assert_eq!(
                vars_of(value),
                vars_of(&en[id]),
                "{lang}/{id}: variable mismatch"
            );
            assert!(!value.is_empty(), "{lang}/{id}: empty translation");
        }
    }
}

/// Fluent files must also be loadable by the actual runtime translator.
#[test]
fn fluent_runtime_translates_every_language() {
    for lang in AVAILABLE_LANGUAGES {
        let i18n = I18n::new(lang);
        let text = i18n.t(
            "batch-finished",
            &[("succeeded", "24"), ("failed", "1"), ("total", "25")],
        );
        for needle in ["24", "1", "25"] {
            assert!(text.contains(needle), "{lang}: {text}");
        }
        assert_ne!(text, "batch-finished", "{lang}: message missing");
        // Every single message resolves for every language (no gaps).
        let en =
            parse_ftl(&std::fs::read_to_string(core_locales().join("en/main.ftl")).unwrap());
        for id in en.keys() {
            let s = i18n.t_plain(id);
            assert_ne!(s, *id, "{lang}: message {id} did not resolve");
        }
    }
}

/// `_locales`: every language must carry exactly the `en` key set and the
/// same placeholder names per message.
#[test]
fn webextension_locales_match_english() {
    let en: Value = serde_json::from_str(
        &std::fs::read_to_string(repo_root().join("extensions/shared/_locales/en/messages.json"))
            .expect("en messages.json"),
    )
    .expect("en messages.json parses");
    let en_keys: BTreeSet<String> = en.as_object().expect("object").keys().cloned().collect();
    assert!(!en_keys.is_empty());

    for lang in AVAILABLE_LANGUAGES {
        let path = repo_root().join(format!("extensions/shared/_locales/{lang}/messages.json"));
        let raw: Value = serde_json::from_str(
            &std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{lang}: {e}")),
        )
        .unwrap_or_else(|e| panic!("{lang}: invalid JSON: {e}"));
        let obj = raw.as_object().expect("{lang}: messages must be an object");
        let keys: BTreeSet<String> = obj.keys().cloned().collect();
        assert_eq!(en_keys, keys, "{lang}: key mismatch");

        for (key, entry) in obj {
            assert!(
                entry["message"].as_str().is_some_and(|m| !m.is_empty()),
                "{lang}/{key}: empty message"
            );
            let en_placeholders: BTreeSet<String> = en[key]
                .get("placeholders")
                .and_then(Value::as_object)
                .map(|p| p.keys().cloned().collect())
                .unwrap_or_default();
            let lang_placeholders: BTreeSet<String> = entry
                .get("placeholders")
                .and_then(Value::as_object)
                .map(|p| p.keys().cloned().collect())
                .unwrap_or_default();
            assert_eq!(
                en_placeholders, lang_placeholders,
                "{lang}/{key}: placeholder mismatch"
            );
        }
    }
}

/// Arabic is RTL; everything else ships LTR.
#[test]
fn text_direction_metadata() {
    assert_eq!(text_direction("ar"), TextDirection::Rtl);
    assert_eq!(text_direction("ar-EG"), TextDirection::Rtl);
    for lang in AVAILABLE_LANGUAGES {
        if lang != "ar" {
            assert_eq!(text_direction(lang), TextDirection::Ltr, "{lang}");
        }
    }
}

/// The engine error enum's Display strings stay language-independent (the
/// translators wrap them), proving the 12-language layer cannot silently
/// drop structured error information.
#[test]
fn error_display_is_language_independent() {
    let err = DownloadError::ChecksumMismatch {
        expected: "abc".into(),
        actual: "def".into(),
    };
    let english = I18n::new("en");
    let japanese = I18n::new("ja");
    let msg_en = english.t(
        "checksum-mismatch",
        &[("expected", "abc"), ("actual", "def")],
    );
    let msg_ja = japanese.t(
        "checksum-mismatch",
        &[("expected", "abc"), ("actual", "def")],
    );
    assert!(msg_en.contains("abc") && msg_en.contains("def"));
    assert!(msg_ja.contains("abc") && msg_ja.contains("def"));
    assert!(err.to_string().contains("abc") && err.to_string().contains("def"));
}
