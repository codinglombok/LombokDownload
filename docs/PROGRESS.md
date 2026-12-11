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
| 1 | `lombokdownload-core` engine | `IN_PROGRESS` | PENDING_RUN — `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test --workspace` | — |
| 2 | FFI (C-ABI), Python, Node.js bindings + CLI | `NOT_STARTED` | PENDING_RUN | — |
| 3 | Native Messaging Host + browser extensions | `NOT_STARTED` | PENDING_RUN | — |
| 4 | i18n (12 languages, Project Fluent + WebExtension `_locales`) | `NOT_STARTED` | PENDING_RUN — `cargo test -p lombokdownload-core --test i18n_completeness` | — |
| 5 | International open-source documentation | `NOT_STARTED` | PENDING_RUN — internal link check, function-name cross-check | — |
| 6 | SHA-pinned GitHub workflows + multi-registry packaging | `NOT_STARTED` | PENDING_RUN — YAML syntax + permissions + 40-char SHA validation | — |

## Module Matrix

| Module | Crate / Path | Status | Evidence / Verification Command | Date |
| --- | --- | --- | --- | --- |
| Workspace & legal foundation | `Cargo.toml`, `LICENSE-MIT`, `LICENSE-APACHE`, `deny.toml` | `VERIFIED` | `cargo metadata --no-deps`; `cargo deny check licenses` | 2026-12-11 |
| Download engine (multi-segment, work-stealing, rate limit) | `crates/lombokdownload-core/src/{engine,segmenter}.rs` | `NOT_STARTED` | PENDING_RUN | — |
| Crash-safe resume (`.ldmeta` atomic write-then-rename) | `crates/lombokdownload-core/src/metadata.rs` | `NOT_STARTED` | PENDING_RUN | — |
| Security (path traversal, SSRF, TLS) | `crates/lombokdownload-core/src/security.rs` | `NOT_STARTED` | PENDING_RUN | — |
| Batch parser (`.txt` / RFC 4180 `.csv`) | `crates/lombokdownload-core/src/batch_parser.rs` | `NOT_STARTED` | PENDING_RUN | — |
| Rotating `.txt` logger | `crates/lombokdownload-core/src/logger.rs` | `NOT_STARTED` | PENDING_RUN | — |
| Integration test suite | `crates/lombokdownload-core/tests/integration_test.rs` | `NOT_STARTED` | PENDING_RUN | — |
| C-ABI FFI + header | `crates/lombokdownload-ffi` | `NOT_STARTED` | PENDING_RUN | — |
| Python bindings (PyO3) | `crates/lombokdownload-py` | `NOT_STARTED` | PENDING_RUN | — |
| Node.js bindings (napi-rs) | `crates/lombokdownload-node` | `NOT_STARTED` | PENDING_RUN | — |
| CLI (`get`/`batch`/`resume`/`verify`) | `crates/lombokdownload-cli` | `NOT_STARTED` | PENDING_RUN | — |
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
