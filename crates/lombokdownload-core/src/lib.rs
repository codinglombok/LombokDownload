//! `lombokdownload-core` — the core download engine of LombokDownload.
//!
//! The crate is intentionally dependency-lean and security-first:
//!
//! * [`engine::DownloadEngine`] — multi-segment HTTP/HTTPS accelerator with
//!   dynamic work-stealing, a bounded batch queue (`tokio::sync::Semaphore`)
//!   with exponential backoff for HTTP 429/503, and a task registry with
//!   pause/resume/status support.
//! * [`metadata`] — crash-safe resume state (`.ldmeta`) written with the
//!   atomic write-then-rename pattern (`tmp` → `sync_all()` → `rename`).
//! * [`logger::RotatingLogger`] — rolling UTF-8 `.txt` logs that never lose a
//!   line and never hold two file handles at once (Windows `os error 32`).
//! * [`security`] — anti path-traversal, Windows reserved device names, and
//!   SSRF protection (loopback/private/link-local, DNS-resolved, redirects
//!   included) with strict `rustls` TLS.
//! * [`batch_parser`] — `.txt` (one URL per line, `#` comments) and RFC 4180
//!   `.csv` batch lists with precise line numbers on errors.
//!
//! Errors are modeled in [`error::DownloadError`] (thiserror) and every
//! configuration value is validated in [`config::DownloadConfig`].

pub mod batch_parser;
pub mod config;
pub mod engine;
pub mod error;
pub mod i18n;
pub mod logger;
pub mod metadata;
pub mod security;
pub mod segmenter;
pub mod timefmt;

pub use batch_parser::{parse_csv_batch, parse_txt_batch, BatchEntry};
pub use config::{DownloadConfig, LogRotationConfig};
pub use engine::{
    BatchSummary, DownloadEngine, DownloadOutcome, DownloadRequest, FileOutcome, TaskInfo,
    TaskStatus,
};
pub use error::DownloadError;
pub use i18n::{text_direction, I18n, TextDirection, AVAILABLE_LANGUAGES};
pub use logger::{LogEntry, RotatingLogger};
pub use metadata::{DownloadMetadata, SegmentState};
pub use security::{resolve_safe_output_path, sanitize_filename, validate_url_security};
pub use segmenter::{plan_segments, FileProbe, TokenBucket};

/// Crate version as declared in `Cargo.toml`.
pub const VERSION: &str = env!("CARGO_PKG_VERSION");
