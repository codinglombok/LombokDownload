# Libraries

Every third-party crate declared by the workspace `Cargo.toml`, what it is
used for, and how its license interacts with the audit gate in `deny.toml`.
The resolved dependency graph (Cargo.lock, 253 packages at v0.1.0) is audited
by `cargo deny check` (licenses + advisories) in the CI `cargo-deny` job and
by the weekly `cargo audit` in [`.github/workflows/security.yml`](../.github/workflows/security.yml).

## Workspace dependency table

| Dependency | Version line (workspace `Cargo.toml`) | Used by | Purpose |
| --- | --- | --- | --- |
| `tokio` | `1.40` with `features = ["full"]` | core, ffi, py, node, nmh, cli, (dev: core tests) | Async runtime, TCP/IO, `JoinSet`, `Semaphore`, intervals — the whole engine is tokio-native |
| `reqwest` | `0.12`, `default-features = false`, `features = ["rustls-tls", "gzip", "stream"]` | core | The only HTTP client: streaming chunked downloads, `Range`/`If-Range` headers, custom `dns::Resolve` and `redirect::Policy`, TLS via rustls only |
| `thiserror` | `2.0` | core | Derives `DownloadError` with per-variant Display strings |
| `anyhow` | `1.0` | cli, nmh | Application-level error context (`Result`, `Context`) in the two binaries |
| `serde` | `1.0` with `features = ["derive"]` | core | Derives Serialize/Deserialize for `DownloadConfig`, `DownloadMetadata`, `SegmentState`, `BatchEntry` |
| `serde_json` | `1.0` | core, nmh (dev: cli tests) | `.ldmeta` serialization and the NMH JSON envelopes |
| `sha2` | `0.10` | core, cli | SHA-256 digest of completed files (`sha256_file()`) and `verify` |
| `url` | `2.5` | core | URL parsing/validation (`url::Url` in security and batch parsing) |
| `csv` | `1.3` | core | RFC 4180 reader for `parse_csv_batch()` (quoted fields, strict record width) |
| `rand` | `0.8` | core | Jitter for queue pacing and exponential backoff (`rand::thread_rng().gen_range`) |
| `clap` | `4.5` with `features = ["derive"]` | cli, nmh | Subcommand/flag definitions for `lombokdownload` and `lombokdownload-nmh` |
| `indicatif` | `0.17` | cli | `MultiProgress`/`ProgressBar` rendering while `poll_until_done()` polls `task_snapshot()` |
| `fluent-bundle` | `0.15` | core | Project Fluent runtime for `I18n` (message formatting with `{$var}`) |
| `unic-langid` | `0.9` | core | BCP-47 `LanguageIdentifier` parsing for bundles and `normalize()` |
| `sys-locale` | `0.3` | core | `detect_system_locale()` best-effort locale detection |
| `pyo3` | `0.22` with `features = ["macros"]` | py | Python binding (`#[pyclass] LombokDownloader`, `#[pymodule] _native`); the `extension-module` feature is enabled by maturin |
| `napi` | `2.16`, `default-features = false`, `features = ["napi4", "async", "tokio_rt"]` | node | Node.js binding runtime: async methods returning Promises on the managed tokio runtime |
| `napi-derive` | `2.16` | node | `#[napi]` attribute macros for the `Downloader` class |
| `cbindgen` | `0.27` | ffi (build-dependency) | Generates `include/lombokdownload.h` from the `ld_*` symbols at build time (`build.rs`) |
| `napi-build` | `2` | node (build-dependency) | napi-rs build glue (`napi_build::setup()`) |

Internal workspace dependency: every frontend crate depends on
`lombokdownload-core = { path = "crates/lombokdownload-core", version = "0.1.0" }`.

Not used: `maturin` is a Python build backend (declared in
`crates/lombokdownload-py/pyproject.toml`, `maturin>=1.5,<2.0`), not a Cargo
dependency.

## License audit

`deny.toml` runs cargo-deny v2 license checks with `confidence-threshold =
0.93` and this explicit allow-list:

```text
MIT, Apache-2.0, BSD-2-Clause, BSD-3-Clause, ISC, Unicode-3.0
```

plus three **documented exceptions**, each with a comment in `deny.toml`
explaining why it is acceptable:

| Exception | Crate | Why it is accepted |
| --- | --- | --- |
| `MPL-2.0` | `cbindgen` (build-dependency of `lombokdownload-ffi`) | File-level (weak) copyleft; used only at build time to generate the C header, never linked into shipped binaries |
| `Apache-2.0 WITH LLVM-exception` | `target-lexicon` (build-dependency of PyO3) | The LLVM exception removes the only practical friction of Apache-2.0 for build tools |
| `CDLA-Permissive-2.0` | `webpki-roots` (rustls root-store data) | Data-only license for the Mozilla root certificate list; no code copyleft |

Notes on how specific crates resolve against the allow-list:

- Most workspace dependencies are themselves `MIT OR Apache-2.0` (reqwest,
  serde, serde_json, sha2, url, rand, clap, fluent-bundle, unic-langid,
  sys-locale, pyo3, thiserror, anyhow) and pass directly.
- `csv` is dual-licensed `Unlicense OR MIT`; cargo-deny accepts a
  disjunctive license when at least one alternative is allowed, so its MIT
  option satisfies the gate.
- `tokio`, `indicatif` and `napi`/`napi-build` are `MIT`; `unicode-ident`
  (transitive) carries `Unicode-3.0` / `(MIT OR Apache-2.0) AND Unicode-3.0`
  — both covered.

## Advisory and supply-chain policy

- `[advisories]` in `deny.toml`: vulnerable (CVE) advisories **fail** the
  check; unmaintained/unsound/yanked notices are reported without failing the
  license gate; `ignore = []` — nothing is waved through.
- `[bans]`: `multiple-versions = "warn"`; no crate is denied outright.
- `[sources]`: only the official `https://github.com/rust-lang/crates.io-index`
  registry is allowed; unknown registries and git sources warn.
- [.github/workflows/security.yml](../.github/workflows/security.yml) adds a
  weekly `cargo audit`, a CycloneDX SBOM (`cargo cyclonedx --all --format
  json`) uploaded as an artifact, and CodeQL analysis for Rust and JavaScript.
- [.github/dependabot.yml](../.github/dependabot.yml) keeps cargo, npm (in
  `crates/lombokdownload-node`), pip (in `crates/lombokdownload-py`) and
  github-actions dependencies on a weekly update schedule.
