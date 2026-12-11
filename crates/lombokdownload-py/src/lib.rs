//! `lombokdownload-py` — Python bindings via PyO3.
//!
//! Exposes `LombokDownloader`, `DownloadConfig` and `BatchSummary` to Python.
//! Stage 0 scaffolding: the binding surface is implemented in Stage 2.

/// Crate version as declared in `Cargo.toml`.
pub const VERSION: &str = env!("CARGO_PKG_VERSION");
