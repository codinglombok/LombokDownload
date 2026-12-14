# Contributing to LombokDownload

Thank you for considering a contribution. LombokDownload is a security-first,
honesty-first project: every documented claim must be provable with a real
command run, and every shipped feature must be real code (no stubs, no
placeholders). This guide explains how to set up, build, test and land your
work.

## Code of conduct

By participating you agree to abide by the
[Contributor Covenant](CODE_OF_CONDUCT.md). Report unacceptable behavior by
opening an issue for the codinglombok maintainers at
<https://github.com/codinglombok/LombokDownload/issues>.

## Development setup

1. Install [rustup](https://rustup.rs/). The repository pins the `stable`
   channel plus the `clippy` and `rustfmt` components in
   [rust-toolchain.toml](rust-toolchain.toml), so a plain `rustup`-managed
   toolchain is all you need:

   ```sh
   rustup component add clippy rustfmt
   ```

2. Install [cargo-deny](https://github.com/EmbarkStudios/cargo-deny) for the
   license/advisory gate configured in [deny.toml](deny.toml):

   ```sh
   cargo install --locked cargo-deny
   ```

3. Optional, depending on what you touch:
   - Python bindings: [maturin](https://www.maturin.rs/) (`pip install maturin`)
     and Python >= 3.8.
   - Node.js bindings: Node.js >= 10 (the e2e smoke was verified with v24).
   - C examples: a C compiler (`gcc`/`clang`/`msvc`).

## Build and test

These are the exact commands CI runs on Ubuntu, Windows and macOS (see
[.github/workflows/ci.yml](.github/workflows/ci.yml)). All of them must pass
locally before you open a PR:

```sh
cargo fmt --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
cargo deny check
```

Notes:

- `cargo test --workspace` includes the i18n completeness gate
  (`crates/lombokdownload-core/tests/i18n_completeness.rs`) and the CLI/NMH
  end-to-end tests, which spawn the real binaries.
- Python extension-module builds intentionally run with the feature off for
  plain tests; CI builds the module separately with
  `cargo build -p lombokdownload-py --features extension-module`.
- The i18n gate reads the Fluent catalogs from
  `crates/lombokdownload-core/locales/` (crate-local, so `cargo publish`
  packages them) and the WebExtension catalogs from
  `extensions/shared/_locales/` at the repository root.
- Anything auxiliary (for example external validation scripts) belongs outside
  the repository and is invoked with an absolute path; the repository itself
  contains only buildable/testable project code.

## Conventional Commits

All commits follow [Conventional Commits](https://www.conventionalcommits.org/):
`type(scope): imperative summary`. Allowed types include `feat`, `fix`, `docs`,
`refactor`, `test`, `chore` and `ci`; the scope names the affected area. The
history so far is the reference style:

```text
chore(repo): initialize LombokDownload workspace, dual-license, and living docs
feat(core): implement multi-segment engine, crash-safe resume, batch queue, and rotating txt logger
feat(bindings,cli): add C-ABI FFI, Python, Node.js bindings, and CLI runner
feat(extension,nmh): add secure Native Messaging Host and Chromium/Firefox extensions
feat(i18n): add 12-language Project Fluent and WebExtension localization
ci(release): add SHA-pinned GitHub workflows and multi-registry packaging
```

Keep one logical change per commit and write the summary in the imperative
mood ("add", not "added").

## Anti-stub rules

These rules are enforced in review and by the PR checklist:

- **No `todo!()` / `unimplemented!()` / placeholder code.** If a feature is
  too large for one PR, implement a complete subset instead of stubbing the
  rest. Panicking placeholders never pass review.
- **Explicit error handling.** Fallible operations return
  `DownloadError` variants (or a language-binding-specific error), never
  `unwrap()` on unknown data, never silently swallowed results. If you truly
  must ignore an error, make it visible with `let _ =` and a comment
  explaining why.
- **Honest [docs/PROGRESS.md](docs/PROGRESS.md) evidence.** A status may only
  read `VERIFIED` when the verification command and its result are recorded in
  the living document. Benchmarks and performance claims stay `PENDING_RUN` /
  `UNVERIFIED` until a real measurement exists (see
  [docs/BENCHMARKS.md](docs/BENCHMARKS.md)).
- **Tests accompany behavior.** New engine behavior gets a unit test and, where
  it involves HTTP, an integration test against the local test server in
  `crates/lombokdownload-core/tests/common/mod.rs`.

## Pull request process

Open your PR against `main` using the template in
[.github/PULL_REQUEST_TEMPLATE.md](.github/PULL_REQUEST_TEMPLATE.md), which asks
you to confirm:

- [ ] `cargo fmt --check` passes
- [ ] `cargo clippy --workspace --all-targets -- -D warnings` passes
- [ ] `cargo test --workspace` passes (includes the i18n completeness gate)
- [ ] `docs/PROGRESS.md` updated with honest evidence for any new claim
- [ ] `CHANGELOG.md` updated under `[Unreleased]`
- [ ] No `todo!()` / `unimplemented!()` / placeholder code
- [ ] Commits follow Conventional Commits

Do not modify `docs/PROGRESS.md` claims you did not personally verify; add a
separate row or note with your own evidence instead. A maintainer reviews,
requests changes if needed, and merges after the full CI matrix is green.

## Internationalization contributions

LombokDownload ships 12 languages. Adding or improving a translation touches
two catalogs that must stay in perfect parity:

1. **Engine / CLI messages (Project Fluent).** Copy
   `crates/lombokdownload-core/locales/en/main.ftl` to
   `crates/lombokdownload-core/locales/<lang>/main.ftl` and translate
   **all 17 message ids**
   (`download-start`, `download-complete`, `download-failed`, `retry-attempt`,
   `server-file-changed`, `range-not-supported`, `checksum-mismatch`,
   `checksum-ok`, `batch-started`, `batch-finished`, `file-paused`,
   `file-resumed`, `concurrency-updated`, `log-rotated`, `ssrf-blocked`,
   `path-traversal-blocked`, `resume-started`). Keep every `{$variable}` name
   identical to the English source.
2. **WebExtension UI strings.** Copy
   `extensions/shared/_locales/en/messages.json` to
   `extensions/shared/_locales/<lang>/messages.json` and translate **all 22
   keys**, preserving the `$COUNT$` placeholder structure (the `placeholders`
   object must stay unchanged).
3. **Register the language** in
   `crates/lombokdownload-core/src/i18n.rs`: add the tag to
   `AVAILABLE_LANGUAGES` and add a `load_bundle` match arm that embeds the new
   `.ftl` file.
4. **Run the gate:**

   ```sh
   cargo test -p lombokdownload-core --test i18n_completeness
   ```

   The test fails on any missing message id, extra id, renamed `$variable`,
   empty translation, or placeholder mismatch — for any of the 12 languages —
   so an incomplete catalog cannot land.

Arabic (`ar`) is the only right-to-left language; it is reported through
`text_direction("ar") == TextDirection::Rtl` and must not be mirrored by hand
in the Fluent strings. Full details are in [docs/I18N_GUIDE.md](docs/I18N_GUIDE.md).

## Reporting bugs and security issues

- Bugs and feature requests: use the issue templates under
  `.github/ISSUE_TEMPLATE/`.
- Security vulnerabilities: **never** open a public issue; follow
  [SECURITY.md](SECURITY.md) (private GitHub security advisory).
