# Governance

This document describes how the LombokDownload project is run: who maintains
it, how decisions are made, how contributions are accepted, how releases are
cut, and how conflicts are resolved.

## Project leadership

LombokDownload follows a **BDFN** model — **Benevolent Dictator For Now** —
held by the **codinglombok** maintainers
(<https://github.com/codinglombok>). The BDFN:

- owns the roadmap and the architectural direction (including the ADR record
  under `docs/ADR/`),
- makes the final call when consensus cannot be reached,
- guards the project's honesty contract (no claims without evidence; see
  [docs/MASTERPLAN.md](docs/MASTERPLAN.md)) and the security posture
  ([SECURITY.md](SECURITY.md)),
- approves and merges pull requests, and cuts releases.

"For now" is deliberate: as the project grows, the maintainers may add
co-maintainers with specific ownership areas (engine, bindings, extensions,
packaging) and move to a formal consensus model. Authority changes are
announced in this file and recorded in `CHANGELOG.md`.

## Decision flow

Decisions fall into three tiers, each with a different weight:

1. **Trivial** (typos, docs wording, dependency bumps that do not change
   behavior): any maintainer merges directly.
2. **Normal changes** (bug fixes, features within the existing architecture,
   test additions): reviewed by at least one maintainer; the PR checklist in
   [.github/PULL_REQUEST_TEMPLATE.md](.github/PULL_REQUEST_TEMPLATE.md) is the
   acceptance bar.
3. **Architectural changes** (new public API surfaces, protocol changes,
   new crates, security-relevant redesigns): an **RFC in the form of an ADR**
   (Architecture Decision Record).

### ADR / RFC process

1. Open a PR adding a numbered document `docs/ADR/NNN-short-name.md`
   (next free number; see the existing
   [001](docs/ADR/001-rust-core-and-c-abi.md),
   [002](docs/ADR/002-atomic-resume-metadata.md),
   [003](docs/ADR/003-rolling-txt-log-rotation.md)) containing at least:
   **Status** (Proposed / Accepted / Superseded), **Context**,
   **Decision**, **Consequences**, **Alternatives considered**.
2. The PR is discussed like any other. Community input via issues is welcome;
   the discussion window is normally two weeks or until no substantive
   objections remain.
3. The BDFN marks the ADR **Accepted** by merging it. Implementation PRs then
   reference the ADR.
4. Superseding a decision: write a new ADR and mark the old one `Superseded by
   ADR-NNN` — decisions are never deleted, only superseded, so the "why"
   history stays intact.

## Contribution acceptance criteria

A contribution is accepted when all of the following hold:

- **It builds and passes the gates**: `cargo fmt --check`,
  `cargo clippy --workspace --all-targets -- -D warnings`,
  `cargo test --workspace`, `cargo deny check` all green on CI's OS matrix.
- **It is complete**: no stubs, no placeholder functions, explicit error
  handling (see [CONTRIBUTING.md](CONTRIBUTING.md), "Anti-stub rules").
- **It is tested**: new behavior ships with unit tests; HTTP-touching behavior
  with integration tests against the local deterministic test server.
- **It is honest**: any claim added to `docs/PROGRESS.md` carries real
  verification evidence; performance numbers remain `UNVERIFIED` /
  `PENDING_RUN` until actually measured.
- **It is compatible with the dual license**: contributors license their work
  under `MIT OR Apache-2.0` by submitting it.
- **It respects i18n parity**: language additions or edits keep message ids,
  `$variable` names and `_locales` placeholders identical to English and pass
  `cargo test -p lombokdownload-core --test i18n_completeness`.

## Release process

Releases are tag-driven and fully automated by the workflows added in Stage 6:

1. A maintainer updates `CHANGELOG.md` (moving `[Unreleased]` entries into a
   versioned section), bumps `version` in the workspace `Cargo.toml` if
   required, and opens a release PR.
2. After merge, the maintainer pushes an annotated tag `v*.*.*` (for example
   `v0.1.0`).
3. The tag push triggers [.github/workflows/release.yml](.github/workflows/release.yml):
   - builds the CLI, NMH host and FFI library for six targets
     (`x86_64`/`aarch64` on Linux, Windows, macOS),
   - packages the Chromium and Firefox extensions with `extensions/shared/`
     bundled into each zip,
   - generates `SHA256SUMS.txt` over all archives and attaches everything to a
     draft GitHub release.
4. Publishing the GitHub release triggers
   [.github/workflows/publish-registries.yml](.github/workflows/publish-registries.yml):
   - `cargo publish` of the six crates to crates.io in dependency order
     (`lombokdownload-core`, then `lombokdownload-ffi`, `lombokdownload-py`,
     `lombokdownload-node`, `lombokdownload-cli`, `lombokdownload-nmh`),
   - PyPI wheels via maturin with OIDC trusted publishing,
   - the npm package `@codinglombok/lombokdownload`.
5. Immediately after the first publish, the packaging manifests are stamped
   with real artifact hashes (Scoop, winget — see `docs/TECH_DEBT.md` TD-014)
   and the Homebrew formula revision is corrected (TD-015). Until then the
   manifests carry the explicit `SET-BY-RELEASE-WORKFLOW-ON-FIRST-PUBLISH`
   marker rather than invented hashes.

Every workflow pins its GitHub Actions to full commit SHAs with a version
comment, and Dependabot keeps actions, Cargo, npm and pip dependencies fresh.

## Conflict resolution

- **Technical disagreements** are settled by evidence first: a failing test,
  a benchmark, a security argument beats an opinion. If evidence does not
  resolve it, the ADR discussion decides; if still deadlocked, the BDFN makes
  the final call and records the rationale in the ADR or the PR.
- **Code-of-conduct conflicts** follow the enforcement ladder in
  [CODE_OF_CONDUCT.md](CODE_OF_CONDUCT.md); reports go through the contact
  channel named there.
- **Security disagreements** (for example, whether a residual risk is
  acceptable) are resolved by the BDFN with input from any reporter of the
  relevant security advisory, and the outcome is documented in
  [docs/THREAT_MODEL.md](docs/THREAT_MODEL.md) or a new ADR.
