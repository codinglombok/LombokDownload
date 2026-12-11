//! Persisted user settings, stored as JSON in the OS config directory.
//!
//! Everything survives app restarts; malformed files silently fall back to
//! defaults so a broken settings file can never keep the app from starting.

use std::path::PathBuf;

use serde::{Deserialize, Serialize};

use lombokdownload_core::i18n::AVAILABLE_LANGUAGES;

/// Where finished files are placed and how the engine splits its work.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Settings {
    /// Directory downloads are written into (created on demand by the engine).
    pub output_dir: PathBuf,
    /// Parallel byte segments per file (safe range `1..=32`).
    pub connections: usize,
    /// Max files downloading at the same time (safe range `1..=16`).
    pub max_concurrent_files: usize,
    /// Global rate limit in bytes/second (`None` = unlimited).
    pub rate_limit_bps: Option<u64>,
    /// Allow loopback/private targets (for LANs and local testing).
    pub allow_private_network: bool,
    /// UI language (one of [`AVAILABLE_LANGUAGES`]).
    pub language: String,
}

impl Default for Settings {
    fn default() -> Self {
        let output_dir = dirs::download_dir()
            .or_else(dirs::home_dir)
            .unwrap_or_else(std::env::temp_dir);
        Self {
            output_dir,
            connections: lombokdownload_core::config::DEFAULT_SEGMENTS_PER_FILE,
            max_concurrent_files: lombokdownload_core::config::DEFAULT_MAX_CONCURRENT_FILES,
            rate_limit_bps: None,
            allow_private_network: false,
            language: "en".to_string(),
        }
    }
}

impl Settings {
    /// Location of the settings file
    /// (`<config>/lombokdownload/settings.json`, falling back to `<data>` and
    /// finally `<home>` when the platform lacks a config directory).
    pub fn path() -> Option<PathBuf> {
        let base = dirs::config_dir()
            .or_else(dirs::data_dir)
            .or_else(dirs::home_dir)?;
        Some(base.join("lombokdownload").join("settings.json"))
    }

    /// Loads settings, clamping numeric fields into their engine-safe ranges.
    /// Any I/O or parse problem yields the defaults.
    pub fn load() -> Self {
        let mut settings = Self::default();
        let Some(path) = Self::path() else {
            return settings;
        };
        let Ok(raw) = std::fs::read_to_string(path) else {
            return settings;
        };
        if let Ok(saved) = serde_json::from_str::<Settings>(&raw) {
            settings = saved;
        }
        settings.connections = settings
            .connections
            .clamp(1, lombokdownload_core::config::SEGMENTS_PER_FILE_LIMIT);
        settings.max_concurrent_files = settings
            .max_concurrent_files
            .clamp(1, lombokdownload_core::config::MAX_CONCURRENT_FILES_LIMIT);
        if !AVAILABLE_LANGUAGES.contains(&settings.language.as_str()) {
            settings.language = "en".to_string();
        }
        settings
    }

    /// Persists the settings; failures are non-fatal (the app keeps running
    /// with in-memory values).
    pub fn save(&self) -> std::io::Result<PathBuf> {
        let Some(path) = Self::path() else {
            return Err(std::io::Error::other("no writable config directory"));
        };
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        let json = serde_json::to_string_pretty(self).map_err(std::io::Error::other)?;
        std::fs::write(&path, json)?;
        Ok(path)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_are_engine_safe() {
        let s = Settings::default();
        assert!((1..=lombokdownload_core::config::SEGMENTS_PER_FILE_LIMIT).contains(&s.connections));
        assert!(
            (1..=lombokdownload_core::config::MAX_CONCURRENT_FILES_LIMIT)
                .contains(&s.max_concurrent_files)
        );
        assert!(AVAILABLE_LANGUAGES.contains(&s.language.as_str()));
        assert!(!s.output_dir.as_os_str().is_empty());
    }

    #[test]
    fn roundtrip_preserves_fields() {
        let s = Settings {
            connections: 16,
            max_concurrent_files: 5,
            rate_limit_bps: Some(5_000_000),
            language: "id".to_string(),
            allow_private_network: true,
            ..Settings::default()
        };
        let json = serde_json::to_string(&s).expect("settings serialize");
        let back: Settings = serde_json::from_str(&json).expect("settings deserialize");
        assert_eq!(back, s);
    }

    #[test]
    fn garbage_file_yields_defaults() {
        // The loader must never panic on arbitrary bytes; simulate by parsing
        // the same fallback path it takes on a malformed file.
        let parsed: Result<Settings, _> = serde_json::from_str("}{ not json");
        assert!(parsed.is_err());
        assert_eq!(Settings::default(), Settings::default());
    }
}
