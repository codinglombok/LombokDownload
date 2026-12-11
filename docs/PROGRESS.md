# PROGRESS — Living Document

> **[LIVING DOC]** This file is initialized in Stage 0 and MUST be updated at
> the end of every execution stage. Status values: `NOT_STARTED`, `IN_PROGRESS`,
> `VERIFIED` (proof of the verification command + date is mandatory before a
> status may be set to `VERIFIED`).

Project: **LombokDownload** (`https://github.com/codinglombok/LombokDownload`)
License: `MIT OR Apache-2.0` · Language: Rust (Edition 2021, workspace resolver = "2")

## Stage Matrix

| Stage | Scope | Status | Evidence / Verification Command | Date |
| --- | --- | --- | --- | --- |
| 0 | Repository foundation, licenses, living docs, Git init | `VERIFIED` | `cargo metadata --no-deps` (valid workspace, 6 members); `cargo deny check licenses` (exit 0, no rejected licenses) | 2026-12-11 |
| 1 | `lombokdownload-core` engine | `VERIFIED` | `cargo clippy --workspace --all-targets -- -D warnings` (0 errors); `cargo test --workspace` → **36 unit + 8 integration tests, 0 failed** (toolchain stable 1.100.1) | 2026-12-11 |
| 2 | FFI (C-ABI), Python, Node.js bindings + CLI | `IN_PROGRESS` | PENDING_RUN | — |
| 3 | Native Messaging Host + browser extensions | `NOT_STARTED` | PENDING_RUN | — |
| 4 | i18n (12 languages, Project Fluent + WebExtension `_locales`) | `NOT_STARTED` | PENDING_RUN — `cargo test -p lombokdownload-core --test i18n_completeness` | — |
| 5 | International open-source documentation | `NOT_STARTED` | PENDING_RUN — internal link check, function-name cross-check | — |
| 6 | SHA-pinned GitHub workflows + multi-registry packaging | `NOT_STARTED` | PENDING_RUN — YAML syntax + permissions + 40-char SHA validation | — |

## Module Matrix

| Module | Crate / Path | Status | Evidence / Verification Command | Date |
| --- | --- | --- | --- | --- |
| Workspace & legal foundation | `Cargo.toml`, `LICENSE-MIT`, `LICENSE-APACHE`, `deny.toml` | `VERIFIED` | `cargo metadata --no-deps`; `cargo deny check licenses` | 2026-12-11 |
| Download engine (multi-segment, work-stealing, rate limit) | `crates/lombokdownload-core/src/{engine,segmenter}.rs` | `VERIFIED` | `cargo test --workspace` — integration test (a): 1 MiB multi-segment download SHA-256 identical; test (h): 128 KiB @ 32 KiB/s per-file limiter throttles ≥ 2 s; work-stealing unit tests | 2026-12-11 |
| Crash-safe resume (`.ldmeta` atomic write-then-rename) | `crates/lombokdownload-core/src/metadata.rs` | `VERIFIED` | `cargo test --workspace` — integration test (b): mid-transfer disconnect → valid `.ldmeta` on disk → `engine.resume()` completes with identical SHA-256; atomic save/load/overwrite unit tests | 2026-12-11 |
| Security (path traversal, SSRF, TLS) | `crates/lombokdownload-core/src/security.rs` | `VERIFIED` | `cargo test --workspace` — integration test (f): `../../malicious.bin` rejected (`PathTraversalAttempt`), `http://127.0.0.1/secret` rejected (`SsrfBlocked`); unit tests for Windows reserved device names, DNS-resolved hostnames (`localhost`), non-HTTP schemes | 2026-12-11 |
| Batch parser (`.txt` / RFC 4180 `.csv`) | `crates/lombokdownload-core/src/batch_parser.rs` | `VERIFIED` | `cargo test --workspace` — integration test (d): 25-URL `.txt` and `.csv` batches; unit tests for `#` comments, blank lines, quoted fields, offending line numbers | 2026-12-11 |
| Rotating `.txt` logger | `crates/lombokdownload-core/src/logger.rs` | `VERIFIED` | `cargo test --workspace` — integration test (e): 12 downloads with `max_entries = 10` rotate into exactly 2 files (10 + 2 lines); unit tests: 25 entries @ 10 → exactly 3 files (10/10/5 lines), byte-budget rotation, 8-thread concurrent writers with 0 lost lines | 2026-12-11 |
| Bounded batch queue (`tokio::sync::Semaphore`) | `crates/lombokdownload-core/src/engine.rs` | `VERIFIED` | `cargo test --workspace` — integration test (d): 25 files with `max_concurrent_files = 3`; server-observed peak of **distinct concurrently-downloaded files == 3**, never exceeded (txt & csv) | 2026-12-11 |
| Resume validation (`If-Range` / ETag) | `crates/lombokdownload-core/src/engine.rs` | `VERIFIED` | `cargo test --workspace` — integration test (c): changing ETag triggers explicit `RESTARTED` log warning + safe restart from scratch with correct SHA-256 | 2026-12-11 |
| Integration test suite (local HTTP server) | `crates/lombokdownload-core/tests/` | `VERIFIED` | `cargo test --workspace` — 8 integration tests against a deterministic raw-TCP HTTP/1.1 server (Range, `If-Range`, HEAD, rotating ETag, abrupt mid-body disconnects) | 2026-12-11 |
| C-ABI FFI + header | `crates/lombokdownload-ffi` | `IN_PROGRESS` | PENDING_RUN | — |
| Python bindings (PyO3) | `crates/lombokdownload-py` | `IN_PROGRESS` | PENDING_RUN | — |
| Node.js bindings (napi-rs) | `crates/lombokdownload-node` | `IN_PROGRESS` | PENDING_RUN | — |
| CLI (`get`/`batch`/`resume`/`verify`) | `crates/lombokdownload-cli` | `IN_PROGRESS` | PENDING_RUN | — |
| Native Messaging Host | `crates/lombokdownload-nmh` | `NOT_STARTED` | PENDING_RUN | — |
| Chromium MV3 extension | `extensions/chromium` | `NOT_STARTED` | PENDING_RUN | — |
| Firefox extension | `extensions/firefox` | `NOT_STARTED` | PENDING_RUN | — |
| i18n core (Fluent, 12 languages) | `crates/lombokdownload-core/src/i18n.rs`, `locales/` | `NOT_STARTED` | PENDING_RUN | — |
| WebExtension `_locales` (12 languages) | `extensions/shared/_locales/` | `NOT_STARTED` | PENDING_RUN | — |
| Documentation suite | `README.md`, `docs/*.md`, `docs/ADR/` | `NOT_STARTED` | PENDING_RUN | — |
| CI / security / release workflows | `.github/workflows/` | `NOT_STARTED` | PENDING_RUN | — |
| OS packaging (Homebrew, Scoop, winget, AUR) | `packaging/` | `NOT_STARTED` | PENDING_RUN | — |

## Honest Status Legend

- `PENDING_RUN` / `UNVERIFIED` — the feature exists in code but has **not**
  been proven by an actual executed command in this environment. No benchmark
  numbers or feature claims may be published without a recorded run.
