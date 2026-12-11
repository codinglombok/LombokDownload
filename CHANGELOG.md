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
