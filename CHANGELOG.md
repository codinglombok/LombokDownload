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

### Added — Stage 2: language bindings & CLI

- `lombokdownload-ffi` — stable C-ABI (`ld_engine_new`, `ld_engine_enqueue_batch_file`,
  `ld_engine_start`, `ld_download_single`, `ld_engine_free`, `ld_string_free`,
  `ld_last_error`) with `catch_unwind` protection on every entry point,
  thread-local error strings, and a cbindgen-generated
  `include/lombokdownload.h` plus a compilable `examples/example.c` for C,
  C++, Go, C#, Dart and Swift consumers.
- `lombokdownload-py` — PyO3 bindings (`LombokDownloader` with
  `download`/`download_batch_file`/`resume`/`pause_task`/`resume_task`/
  `task_snapshot`), maturin `pyproject.toml`, `__init__.pyi` typing stubs and
  `py.typed`; verified end-to-end against a local HTTP server.
- `lombokdownload-node` — napi-rs bindings (Promise-based async
  `download`/`downloadBatchFile`/`resume`, task controls, snapshots) with
  `package.json` (`@codinglombok/lombokdownload`), `index.js` loader and
  hand-maintained `index.d.ts`; verified end-to-end with Node v24.
### Added — Stage 4: 12-language internationalization

- `crates/lombokdownload-core/src/i18n.rs` — Project Fluent localization
  (`fluent-bundle` + `unic-langid` + `sys-locale`) with all translation files
  embedded at compile time, deterministic `en` fallback, base-language
  matching (`pt-BR` → `pt`, `zh-CN` → `zh-Hans`) and RTL metadata for Arabic.
- `locales/{en,id,zh-Hans,es,ar,hi,fr,de,ja,ko,pt,ru}/main.ftl` — complete
  translations of 17 engine/CLI messages with identical `$variable` sets.
- `extensions/shared/_locales/<lang>/messages.json` — 22 UI keys per language
  (incl. `$COUNT$` placeholders) for both browser extensions.
- `tests/i18n_completeness.rs` — acceptance gate proving 100% message-ID +
  variable parity across all 12 languages (Fluent and `_locales`), runtime
  resolution of every message, and RTL flags.

### Added — Stage 3: Native Messaging Host & browser extensions

- `lombokdownload-nmh` — Native Messaging Host speaking the 32-bit
  native-endian length-prefixed JSON framing on stdio with a hard 1 MiB
  per-message cap; JSON-RPC commands `ping`, `enqueue_single`, `enqueue_batch`
  (URLs array or batch file), `get_status`, `pause_task`, `resume_task`,
  `update_concurrency`; `install` subcommand writing host manifests for
  Chrome/Chromium/Edge (Linux paths + macOS + Windows HKCU registry) and
  Firefox; dedicated tokio runtime per host process with rotating-log support.
- `extensions/shared` — cross-browser native-messaging client
  (`nmh-client.js`), download interception policy with default + user
  extension/domain exclusions (`exclusion.js`), and a self-contained batch
  link grabber (`grabber.js`) injectable via `scripting.executeScript`.
- `extensions/chromium` — Manifest V3 (service worker, no inline scripts for
  CSP), downloads.onCreated interception, responsive popup with concurrency
  setting, link grabber and live queue status with pause/resume.
- `extensions/firefox` — Manifest V2 WebExtension with the same feature set
  and `browser_specific_settings.gecko.id = lombokdownload@codinglombok.org`.
- 8 NMH acceptance tests: framing roundtrip, oversized-frame rejection,
  dispatch, batch forwarding into the core engine, spawned-process stdio e2e,
  manifest installation, and JSON validation of both extension manifests.

- `lombokdownload-cli` — `clap` + `indicatif` CLI with `get`, `batch`
  (`.txt`/RFC 4180 `.csv`, `--concurrent-files`, `--log-dir`,
  `--log-max-entries`, `--log-max-bytes`), `resume` and `verify` subcommands;
  human-readable rate limits (`5MB`, `512KiB`, plain bytes); 4 end-to-end
  tests spawning the real binary.

