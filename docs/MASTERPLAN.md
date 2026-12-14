# Masterplan

This document is the roadmap contract for LombokDownload. It states what is in
scope for each version, what is deliberately out of scope, and the honesty
contract every contributor signs up to. The per-stage execution record with
verification evidence lives in [PROGRESS.md](PROGRESS.md); known compromises
live in [TECH_DEBT.md](TECH_DEBT.md).

## Where we are: v0.1.0 (this scope)

v0.1.0 is the complete Stage 0-6 scope of the initial plan, with stages 0-4 and
6 marked `VERIFIED` in [PROGRESS.md](PROGRESS.md) and Stage 5 (this
documentation suite) closing the last gap. In scope were:

- **Stage 0 — Foundation.** Cargo workspace with 6 crates, dual `MIT OR
  Apache-2.0` licensing, living documents, `deny.toml`, `rust-toolchain.toml`.
- **Stage 1 — Core engine** (`lombokdownload-core`). Multi-segment downloads
  with work-stealing (`MIN_STEAL_BYTES = 256 KiB`), crash-safe `.ldmeta` resume
  with atomic write-then-rename, bounded batch queue (default `3` files,
  range `1..=16`), rotating `.txt` logger, security layer (SSRF, path
  traversal, rustls TLS), `.txt`/`.csv` batch parsing, token-bucket rate
  limiting, 12-language Fluent i18n.
- **Stage 2 — Language bindings and CLI.** C-ABI (`lombokdownload-ffi`) with a
  cbindgen header, Python (`lombokdownload-py`), Node.js
  (`lombokdownload-node`), and the `get`/`batch`/`resume`/`verify` CLI.
- **Stage 3 — Native Messaging Host and extensions.** `lombokdownload-nmh`
  with framed JSON over stdio (1 MiB cap) and seven methods; Chromium MV3 and
  Firefox MV2 extensions with interception policy, link grabber and popup.
- **Stage 4 — Internationalization.** 12 languages in
  `crates/lombokdownload-core/locales/*/main.ftl`
  (17 message ids each) and `extensions/shared/_locales/*/messages.json`
  (22 keys each), enforced by the i18n completeness gate.
- **Stage 5 — International documentation.** This documentation suite
  (README, architecture, protocol spec, threat model, guides, ADRs).
- **Stage 6 — CI, security and release.** SHA-pinned GitHub workflows (CI on
  three operating systems, cargo-audit/SBOM/CodeQL, tag-driven release with
  SHA256SUMS, registry publishing), Dependabot, and Homebrew/Scoop/winget/AUR
  packaging manifests (hashes stamped at first tagged release, TD-014/TD-015).

## Roadmap: v0.2.0 -> v1.0.0

Versions are cumulative and pull items from [TECH_DEBT.md](TECH_DEBT.md) first.

### v0.2.0 — ergonomics and platform proof

- Deferred-cancellation queue for `set_max_concurrent_files` decreases, so a
  reduction applies to running downloads too (TD-005).
- Full `Retry-After` support: HTTP-date form in addition to the seconds form
  (TD-006).
- Task-handle API in core so enqueue responses can return stable ids
  immediately (TD-011), plus a status-to-locale-key map for the popup
  (TD-013).
- pyo3 upgrade past 0.22 to drop the scoped clippy allow (TD-010), and an
  optional napi CLI generation step to keep `index.d.ts` machine-checked
  (TD-009).
- CI tuning for the timing-sensitive batch-parallelism proof (TD-008).
- Criterion micro-benchmarks and hyperfine macro-benchmarks per
  [BENCHMARKS.md](BENCHMARKS.md), replacing `UNVERIFIED / PENDING_RUN`
  markers with real measurements.

### v0.3.x — protocol and distribution maturity

- NMH host manifest installation hardening and a `doctor`/diagnostics mode for
  support workflows.
- Plugin surface for interception policy of the browser extensions (user
  rules beyond the built-in exclusion lists).
- Additional packaging channels polished for upstream submission (Homebrew
  core, winget community manifest, AUR votes) once the first releases exist.
- Optional proxy support (explicit, user-configured; never credential-bearing
  in config files written by the tool).

### v1.0.0 — stability contract

- One full release cycle without breaking changes to the public surfaces: the
  Rust API of `lombokdownload-core`, the C ABI (`ld_*` functions and
  `LdStatus` codes), the `.ldmeta` schema (versioned), the NMH JSON protocol,
  and the CLI flags documented in the README.
- Documentation, tests and benchmarks complete and verified on all six release
  targets.
- Security audit of the whole threat model ([THREAT_MODEL.md](THREAT_MODEL.md))
  with no open high-severity items.

## Non-goals

These are explicit non-goals. Proposals that fall into one of these buckets are
rejected at the RFC stage (recorded in `docs/ADR/`):

- **No torrent or FTP support.** LombokDownload is an HTTP/HTTPS accelerator.
  BitTorrent, FTP, SFTP and other protocols require threat models and
  transports we do not want to own. The scheme allow-list in
  `validate_url_security()` is a feature, not a limitation.
- **No graphical user interface.** The CLI, the library APIs and the browser
  popup are the interfaces. A GUI would multiply platform surface without
  adding download capability.
- **No daemon protocol beyond NMH.** The Native Messaging Host speaks framed
  JSON on stdio to registered browser extensions — that is the entire
  inter-process protocol. There is no TCP socket, no REST server, no
  always-on daemon to talk to.
- **No credential handling.** No cookie jars, no login flows, no credential
  storage or forwarding. Downloads are unauthenticated; if a URL requires
  auth, that download belongs to another tool.
- **No content rewriting.** Files land byte-exact as the server sent them;
  no transcoding, no automatic extraction of archives.

## The honesty contract

LombokDownload's differentiator is not only speed — it is that every claim in
this repository is provable. The rules:

1. **No claim without a command.** A status of `VERIFIED` in
   [PROGRESS.md](PROGRESS.md) always names the verification command and its
   outcome. Status values other than `NOT_STARTED` / `IN_PROGRESS` /
   `VERIFIED` do not exist.
2. **No invented numbers.** Benchmark result tables stay marked
   `UNVERIFIED / PENDING_RUN` until `cargo bench` or `hyperfine` actually ran
   ([BENCHMARKS.md](BENCHMARKS.md)); packaging manifests never contain
   fabricated hashes (TD-014).
3. **No silent stubs.** Missing functionality is either implemented or
   explicitly listed in [TECH_DEBT.md](TECH_DEBT.md) with an id and a target —
   never hidden behind a placeholder that compiles.
4. **No de-scoping in silence.** If a promised capability turns out to be
   impossible or harmful, it moves to the non-goals list above with a written
   rationale (usually as an ADR), instead of quietly rotting away in an
   untracked wish list.
5. **Residual risks are documented, not hidden.** The threat model states what
   the mitigations do *not* cover, in the open.
