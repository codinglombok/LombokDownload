//! Engine configuration with strict validation.

use serde::{Deserialize, Serialize};

use crate::error::DownloadError;

/// Default number of files downloaded concurrently in a batch.
pub const DEFAULT_MAX_CONCURRENT_FILES: usize = 3;
/// Inclusive upper bound for `max_concurrent_files` (safe range `1..=16`).
pub const MAX_CONCURRENT_FILES_LIMIT: usize = 16;
/// Default number of parallel segments per file.
pub const DEFAULT_SEGMENTS_PER_FILE: usize = 4;
/// Inclusive upper bound for `segments_per_file` (safe range `1..=32`).
pub const SEGMENTS_PER_FILE_LIMIT: usize = 32;
/// Default delay (ms) inserted between queue starts of batch entries.
pub const DEFAULT_QUEUE_DELAY_MS: u64 = 200;
/// Default base delay (ms) for exponential backoff on HTTP 429/503.
pub const DEFAULT_REQUEST_DELAY_MS: u64 = 250;
/// Default retry budget per file / per segment.
pub const DEFAULT_MAX_RETRIES: u32 = 5;

/// Rotation thresholds for the rolling UTF-8 `.txt` activity log.
///
/// Rotation happens when **either** threshold is reached: the logger
/// flushes, syncs and drops the old file handle, then opens
/// `lombokdownload_YYYYMMDD_NNN.txt` with the next sequence number.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct LogRotationConfig {
    /// Rotate after this many log entries have been written (e.g. `1000`).
    pub max_entries: Option<usize>,
    /// Rotate when the current log file reaches this size in bytes
    /// (e.g. `5_242_880` = 5 MB).
    pub max_bytes: Option<u64>,
}

impl LogRotationConfig {
    /// `true` when at least one rotation threshold is configured.
    pub fn is_enabled(&self) -> bool {
        self.max_entries.is_some() || self.max_bytes.is_some()
    }

    /// Validates the thresholds.
    pub fn validate(&self) -> Result<(), DownloadError> {
        if self.max_entries == Some(0) {
            return Err(DownloadError::InvalidConfig(
                "log_rotation.max_entries must be at least 1".to_string(),
            ));
        }
        if self.max_bytes == Some(0) {
            return Err(DownloadError::InvalidConfig(
                "log_rotation.max_bytes must be at least 1".to_string(),
            ));
        }
        Ok(())
    }
}

/// Engine-wide configuration. All values are validated by
/// [`DownloadConfig::validate`] before the engine starts.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DownloadConfig {
    /// Maximum number of files downloaded at the same time (safe range
    /// `1..=16`, default `3`).
    pub max_concurrent_files: usize,
    /// Number of parallel HTTP `Range` segments per file (safe range
    /// `1..=32`, default `4`).
    pub segments_per_file: usize,
    /// Global token-bucket rate limit in bytes/second across all files.
    pub global_rate_limit_bps: Option<u64>,
    /// Per-file token-bucket rate limit in bytes/second.
    pub per_file_rate_limit_bps: Option<u64>,
    /// Base delay in milliseconds for exponential backoff on HTTP 429/503.
    pub request_delay_ms: u64,
    /// Delay in milliseconds inserted between queue starts of batch entries
    /// (plus random jitter) to avoid thundering-herd bursts.
    pub queue_delay_ms: u64,
    /// Retry budget per file for retryable errors (network, 429, 503).
    pub max_retries_per_file: u32,
    /// Retry budget per segment for retryable errors.
    pub max_retries_per_segment: u32,
    /// Rotation thresholds for the rolling `.txt` activity log.
    pub log_rotation: LogRotationConfig,
    /// When `false` (default), any URL resolving to a loopback / private /
    /// link-local address is rejected (SSRF protection).
    pub allow_private_network: bool,
}

impl Default for DownloadConfig {
    fn default() -> Self {
        Self {
            max_concurrent_files: DEFAULT_MAX_CONCURRENT_FILES,
            segments_per_file: DEFAULT_SEGMENTS_PER_FILE,
            global_rate_limit_bps: None,
            per_file_rate_limit_bps: None,
            request_delay_ms: DEFAULT_REQUEST_DELAY_MS,
            queue_delay_ms: DEFAULT_QUEUE_DELAY_MS,
            max_retries_per_file: DEFAULT_MAX_RETRIES,
            max_retries_per_segment: DEFAULT_MAX_RETRIES,
            log_rotation: LogRotationConfig::default(),
            allow_private_network: false,
        }
    }
}

impl DownloadConfig {
    /// Validates every field against its safe range.
    pub fn validate(&self) -> Result<(), DownloadError> {
        if !(1..=MAX_CONCURRENT_FILES_LIMIT).contains(&self.max_concurrent_files) {
            return Err(DownloadError::InvalidConfig(format!(
                "max_concurrent_files must be in 1..={}, got {}",
                MAX_CONCURRENT_FILES_LIMIT, self.max_concurrent_files
            )));
        }
        if !(1..=SEGMENTS_PER_FILE_LIMIT).contains(&self.segments_per_file) {
            return Err(DownloadError::InvalidConfig(format!(
                "segments_per_file must be in 1..={}, got {}",
                SEGMENTS_PER_FILE_LIMIT, self.segments_per_file
            )));
        }
        if let Some(bps) = self.global_rate_limit_bps {
            if bps == 0 {
                return Err(DownloadError::InvalidConfig(
                    "global_rate_limit_bps must be greater than 0".to_string(),
                ));
            }
        }
        if let Some(bps) = self.per_file_rate_limit_bps {
            if bps == 0 {
                return Err(DownloadError::InvalidConfig(
                    "per_file_rate_limit_bps must be greater than 0".to_string(),
                ));
            }
        }
        self.log_rotation.validate()?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_are_valid_and_match_spec() {
        let cfg = DownloadConfig::default();
        cfg.validate().expect("default config must be valid");
        assert_eq!(cfg.max_concurrent_files, 3);
        assert_eq!(cfg.segments_per_file, 4);
        assert!(!cfg.allow_private_network);
        assert_eq!(cfg.log_rotation, LogRotationConfig::default());
    }

    #[test]
    #[allow(clippy::field_reassign_with_default)]
    fn bounds_are_enforced() {
        let mut cfg = DownloadConfig::default();
        cfg.max_concurrent_files = 0;
        assert!(cfg.validate().is_err());
        cfg.max_concurrent_files = 17;
        assert!(cfg.validate().is_err());
        cfg.max_concurrent_files = 16;
        cfg.validate().expect("16 is the inclusive upper bound");
        cfg.segments_per_file = 33;
        assert!(cfg.validate().is_err());
        cfg.segments_per_file = 32;
        cfg.validate().expect("32 is the inclusive upper bound");
        cfg.segments_per_file = 1;
        cfg.validate().expect("1 is the inclusive lower bound");
        cfg.log_rotation.max_entries = Some(0);
        assert!(cfg.validate().is_err());
    }
}
