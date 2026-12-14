# Changelog

All notable changes to this project will be documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/),
and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [0.1.1] - 2026-12-14

### Fixed

- ci: `cargo fmt --check` failed on all three CI OSes since the crate-local
  locales move (`19b187e`): two `parse_ftl` call sites in
  `crates/lombokdownload-core/tests/i18n_completeness.rs` were not
  rustfmt-clean. Reformatted so the CI gate passes again.
- ci(publish): the crates.io publish failed for v0.1.0 while packaging
  `lombokdownload-core`: `include_str!` pulled the 12 engine `.ftl`
  catalogs from the repository root (`src/../../../locales/…`), which does
  not exist inside the packaged crate, so `cargo publish` verification
  aborted with `couldn't read … No such file or directory` for every
  language. The catalogs now live in `crates/lombokdownload-core/locales/`
  (crate-local, so `cargo publish` packages them), the `load_bundle()`
  arms embed `../locales/<lang>/main.ftl`, and the i18n completeness gate
  and the translation docs point at the new location.
- ci(publish): registry publishing is now idempotent for re-runs — the
  crates.io job skips crate versions that already exist (checked via the
  crates.io API), the PyPI jobs skip wheel files that are already uploaded
  (compared by filename against pypi.org), and the npm job skips a version
  that npm already has. A failed publish run can simply be re-run from the
  Actions tab without bumping versions.
- ci(publish): the PyPI jobs now declare the `pypi` GitHub environment;
  that is the environment the PyPI trusted publisher must be registered
  with (one-time pending-publisher setup — see `docs/RELEASING.md`).

### Added

- `docs/RELEASING.md`: release runbook with the one-time registry setup
  (PyPI trusted publisher, crates.io `CARGO_REGISTRY_TOKEN`, npm
  `NPM_TOKEN`), the tag-driven release flow, and troubleshooting for the
  two failures observed on the v0.1.0 publish run (PyPI
  `invalid-publisher` and the missing `locales/` files during crates.io
  packaging).

## [0.1.0] - 2026-12-12

### Changed

- Upgraded the workspace dependency set: `pyo3` 0.22 → 0.29 (clears
  RUSTSEC-2025-0020 and RUSTSEC-2026-0177 reported by `cargo-deny` /
  `cargo-audit`), `rand` 0.8 → 0.10, `sha2` 0.10 → 0.11, `fluent-bundle`
  0.15 → 0.16, `cbindgen` 0.27 → 0.29 (regenerated `lombokdownload.h`
  with C23 fixed-type enums, C11-compatible fallback), and
  `napi`/`napi-derive` 2.16 → 3.8 (`napi-build` stays 2.7 per napi-rs 3).
  Code adjustments: `rand::thread_rng().gen_range(..)` →
  `rand::random_range(..)`, pyo3 `new_bound`/`empty_bound`/
  `wrap_pyfunction_bound!`/`allow_threads` → the 0.29 names
  (`new`, `empty`, `wrap_pyfunction!`, `detach`).
- Documented the two remaining `quick-xml` 0.30 advisories
  (RUSTSEC-2026-0194 / RUSTSEC-2026-0195) as accepted in `deny.toml` and
  `audit.toml`: the crate is pinned transitively by `eframe` 0.29's Linux
  accessibility stack and only parses AT-SPI data from the session D-Bus
  (not attacker-controlled input). Removal is tracked as TD-020 and happens
  with the next `eframe` upgrade.

### Fixed

- Windows: `b_disconnect_then_resume_succeeds` was flaky on Windows CI.
  `DownloadMetadata::save()` removed the existing `.ldmeta` before renaming
  (a non-atomic window), and `std::fs::rename` on Windows already replaces
  the destination (MoveFileExW with MOVEFILE_REPLACE_EXISTING), so the
  remove-then-rename dance was unnecessary. Windows Defender on GitHub
  runners briefly holds just-closed files open, which made the initial save
  fail with a sharing violation; the engine then aborted before any worker
  ran and no `.ldmeta` existed. The save is now a single rename with a short
  retry backoff (6 attempts over ~310 ms) to absorb transient AV locks.
- SonarCloud `githubactions:S8549` (security rating C on new code): four
  `cargo build` steps ran without `--locked` (ci.yml py/node/ffi, and the
  npm binding build in publish-registries.yml). All now pass `--locked` so
  CI fails loudly if `Cargo.lock` is ever out of date.
- CI: `test (ubuntu-latest)` failed at "compile the C example against the
  header" because nothing built `liblombokdownload_ffi.so` first (earlier
  steps only build the `py` and `node` cdylibs); ci.yml now runs
  `cargo build -p lombokdownload-ffi` before the link check.
- CI: the C example link check was skipped on Windows; it now compiles the
  example with MSVC (`cl.exe` via `vcvars64`, linking against
  `lombokdownload_ffi.dll.lib`) so the Windows compiler is exercised on
  every push as well.
- CI (Windows): `cli_resume_after_interrupted_download` failed its
  completed-download cleanup assertion — `remove_files()` swallowed a
  transient sharing violation on the freshly saved `.ldmeta` (real-time AV
  lock), leaving the state file behind so the file still looked resumable.
  The removal now retries with the same short backoff as the atomic save.
- CI: `test (macos-latest)` failed at "build Python extension module" —
  `lombokdownload-py` never emitted the macOS extension-module linker args
  (`-undefined dynamic_lookup`), so the cdylib tried to link libpython.
  Added a build.rs calling
  `pyo3_build_config::add_extension_module_link_args()` per the official
  pyo3 "Building and distribution" guide.
- `install_writes_host_manifests` NMH acceptance test is platform-aware:
  it hard-coded the Linux manifest layout (4 files under `~/.config`) and
  therefore failed on Windows (2 files under `AppData/Local/lombokdownload`).
  Windows, macOS and Linux now assert their real layouts.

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
### Added — Stage 5: international open-source documentation

- Root governance set: `README.md` (badges, Mermaid architecture diagram,
  CLI/Python/Node/C usage with the real API, extension + NMH install guide,
  docs index), `CONTRIBUTING.md` (Conventional Commits, anti-stub contract,
  i18n contribution flow), `CODE_OF_CONDUCT.md` (Contributor Covenant v2.1),
  `SECURITY.md` (private reporting, implemented mitigations, 48h/7d/90d
  timeline), `GOVERNANCE.md` (BDFN, ADR flow, release process), `CITATION.cff`.
- `docs/` suite: MASTERPLAN (roadmap + non-goals), ARCHITECTURE (Mermaid state
  machine, bounded queue, rotation lifecycle, SSRF layers), PROTOCOL_SPEC
  (`.ldmeta` schema, log format, batch formats, NMH envelopes, C-ABI table),
  THREAT_MODEL (STRIDE per component, residual risks), LIBRARIES (20
  dependencies + license audit), FFI_PORTING_GUIDE (C/C++/Go/C#/Dart/Swift),
  I18N_GUIDE, TESTING_STRATEGY, BENCHMARKS (methodology only, every result
  `UNVERIFIED / PENDING_RUN`), AUDIT_CHECKLIST, FULL_SUMMARY, and ADRs 001–003.
- Internal link check: 23 markdown files, 0 failures; no placeholder tokens.

### Added — Stage 6: SHA-pinned CI, security & release workflows

- `.github/workflows/ci.yml` — 3-OS matrix (Ubuntu/Windows/macOS):
  `cargo fmt --check`, `cargo clippy --workspace --all-targets -- -D warnings`,
  the full test suite including the i18n completeness gate, Python/Node/FFI
  builds and a real `gcc` link of the C example; separate cargo-deny job.
- `.github/workflows/security.yml` — weekly + per-push `cargo audit`,
  CycloneDX SBOM generation, and CodeQL analysis for Rust & JavaScript.
- `.github/workflows/release.yml` — tag-driven builds for six targets
  (linux/windows/macOS × x86_64/aarch64), browser-extension zips with shared
  code bundled, `SHA256SUMS.txt`, draft GitHub release with all assets.
- `.github/workflows/publish-registries.yml` — crates.io in dependency order,
  PyPI wheels via maturin-action with OIDC trusted publishing, npm publish.
- Every `uses:` is pinned to a full 40-character commit SHA with a version
  comment (SHAs fetched from upstream via `git ls-remote`); least-privilege
  `permissions` on every job; Dependabot keeps cargo, npm, pip and
  github-actions fresh.
- `.github/dependabot.yml`, issue templates (bug/feature) and PR template.
- `packaging/` — Homebrew formula, Scoop manifest, winget singleton manifest
  and AUR PKGBUILD.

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

### Added — Stage 7: desktop GUI (IDM/FDM-style window)

- `lombokdownload-gui` — egui/eframe 0.29 desktop front end calling
  `lombokdownload-core` directly (private 2-worker tokio runtime + 150 ms
  snapshot polling; synchronous `pause_task`/`resume_task`/
  `set_max_concurrent_files` from the UI thread; no engine logic duplicated).
  Toolbar (URL + add/open-folder/clear-finished), settings panel (output
  folder quick picks, segments 1–32, live concurrency 1–16, `5MB`-syntax rate
  limit with Apply & restart, private-network allowance, language selector),
  queue rows (status chip, live progress bar with bytes + measured speed,
  per-row pause/resume/retry), and an aggregate status bar with event notices.
- GUI i18n — embedded Fluent `gui.ftl` for the same 12 languages as the core
  (`en id zh-Hans es ar hi fr de ja ko pt ru`), `en` fallback, live language
  switching, and a test asserting every one of the 23 UI labels exists in
  every language.
- Settings persistence — `settings.json` in the OS config dir
  (`dirs`), load with range clamping + language validation, silent fallback to
  defaults on malformed files.
- Desktop packaging — `[package.metadata.deb]` (`cargo-deb`: `/usr/bin`
  binary, `.desktop` entry, hicolor SVG icon), Inno Setup script
  `packaging/windows/lombokdownload-gui.iss` (GUI + CLI + NMH, desktop/start
  menu shortcuts, icon `.ico`), and generated icons
  (`packaging/icon/lombokdownload.{svg,ico}` + 256 px PNG).
- `release.yml` — GUI binary added to all six target archives; new
  `windows-installer` job (Inno Setup via Chocolatey, version stamped from the
  tag) and `linux-deb` job (`cargo-deb`); SHA256SUMS now covers every asset.
- ADR-004 records the egui/eframe choice over Tauri/GTK/Electron and its
  consequences (TD-016/017/018).
