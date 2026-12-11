//! `lombokdownload-core` — the core download engine of LombokDownload.
//!
//! This crate hosts the whole engine: multi-segment HTTP/HTTPS download
//! acceleration with dynamic work-stealing, crash-safe resume metadata
//! (`.ldmeta`, atomic write-then-rename), a bounded-concurrency batch queue,
//! a rotating UTF-8 `.txt` logger, security-by-design primitives (anti path
//! traversal, SSRF protection, strict TLS), RFC 4180 batch parsing, and the
//! Project Fluent based i18n layer.
//!
//! Stage 0 scaffolding: the implementation modules are added in Stage 1.

/// Crate version as declared in `Cargo.toml`.
pub const VERSION: &str = env!("CARGO_PKG_VERSION");
