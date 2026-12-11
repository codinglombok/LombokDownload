# Changelog

All notable changes to this project will be documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/),
and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [Unreleased]

### Added

- Cargo workspace with 6 crates (`lombokdownload-core`, `lombokdownload-ffi`,
  `lombokdownload-py`, `lombokdownload-node`, `lombokdownload-cli`,
  `lombokdownload-nmh`) under a dual license `MIT OR Apache-2.0`.
- `rust-toolchain.toml` pinning the `stable` channel with `clippy` and
  `rustfmt` components.
- `deny.toml` configuration for `cargo-deny` (license audit + CVE advisories).
- Living documents: `docs/PROGRESS.md` and `docs/TECH_DEBT.md`.
- `.gitignore` and `.editorconfig` for a clean cross-platform checkout.

### Added — Stage 1: `lombokdownload-core` engine

- `engine::DownloadEngine` — multi-segment HTTP/HTTPS accelerator over
  `reqwest` (`rustls-tls`) with dynamic byte-range work-stealing, a bounded
  batch queue (`tokio::sync::Semaphore`, `max_concurrent_files` default 3,
  range `1..=16`), jittered queue pacing, exponential backoff with
  `Retry-After` support for HTTP 429/503, and a task registry with
  pause/resume/status plus runtime `max_concurrent_files` updates.
- `metadata` — crash-safe resume state `<file>.ldmeta` written with the
  atomic write-then-rename pattern (`.tmp` → `sync_all()` → `rename`),
  storing ETag / Last-Modified / total size / per-segment state; `If-Range`
  validation on resume with explicit `RESTARTED` warning + safe restart when
  the server file changed.
- `logger::RotatingLogger` — thread-safe rolling UTF-8 `.txt` activity log
  (`[TIMESTAMP_UTC] | STATUS | HTTP_CODE | BYTES | AVG_SPEED | FILENAME | URL
  | ERROR_MSG`) rotating on `max_entries` and/or `max_bytes` thresholds with
  flush + `sync_all` + explicit handle drop before every new file.
- `security` — strict filename sanitization (path traversal, separators, NUL,
  Windows reserved device names), safe output-path resolution with
  canonical-prefix defense, and SSRF protection (scheme allow-list, private /
  loopback / link-local IP literals, DNS-resolved hostnames via a custom
  reqwest resolver, redirect-hop validation).
- `batch_parser` — `.txt` (one URL per line, `#` comments) and RFC 4180
  `.csv` (`url,filename,subdir,sha256,connections`) with 1-based line numbers
  on every error.
- `segmenter` — file probing (`HEAD` + 1-byte ranged `GET` fallback),
  segment planning, and a token-bucket rate limiter (global + per-file).
- `config` — fully validated `DownloadConfig` with spec defaults
  (`segments_per_file` 4, range `1..=32`; secure `allow_private_network`).
- 36 unit tests + 8 integration tests (multi-segment SHA-256 equality,
  disconnect/resume, ETag-change restart, bounded 25-URL txt/csv batches,
  logger rotation, traversal/SSRF rejection, single-stream fallback, rate
  limiting) backed by a deterministic local HTTP test server.

