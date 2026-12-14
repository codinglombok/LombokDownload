# Audit Checklist

An actionable checklist for auditing a LombokDownload release or reviewing a
PR that touches security-relevant code. Each item names the artifact to check
in the real source tree. The stage-by-stage execution record is
[PROGRESS.md](PROGRESS.md); known open items are [TECH_DEBT.md](TECH_DEBT.md).

## 1. Security

- [ ] **SSRF layer 1 — scheme allow-list**: only `http`/`https` accepted by
      `validate_url_security()` in `crates/lombokdownload-core/src/security.rs`;
      negative unit test covers `file:`, `ftp:`, `gopher:`.
- [ ] **SSRF layer 2 — IP literals**: `is_private_ip()` covers IPv4 loopback/
      private/link-local/CGNAT 100.64.0.0/10/benchmark 198.18.0.0/15,
      broadcast, unspecified; IPv6 loopback/unique-local/link-local and
      IPv4-mapped IPv6.
- [ ] **SSRF layer 3 — DNS resolution**: `validate_url_security_resolved()`
      resolves hostnames; `SsrfResolver` (engine.rs) re-checks every
      resolution performed by the client (DNS rebinding covered).
- [ ] **SSRF layer 4 — redirects**: `ssrf_redirect_policy()` validates scheme
      and host per hop, caps redirects at 10.
- [ ] **Secure default**: `allow_private_network` defaults to `false`
      everywhere (config.rs, CLI flag `default_value_t = false`, NMH run
      flag, FFI `ld_engine_new` int arg, Python/Node constructor defaults).
- [ ] **Path traversal — sanitize**: `sanitize_filename()` rejects `..`,
      `/`, `\`, NUL, control chars; replaces `<>:"|?*`; trims trailing dots;
      200-char cap; fallback `download.bin`.
- [ ] **Path traversal — Windows reserved names**: `WINDOWS_RESERVED`
      (22 entries) rejected incl. `CON.txt`-style extension variants; a name
      becoming reserved after sanitization is prefixed with `_`.
- [ ] **Path traversal — canonical defense**: `resolve_safe_output_path()`
      rejects absolute paths/drive prefixes, sanitizes every component, and
      canonicalizes the deepest existing ancestor into the canonical base.
- [ ] **TLS**: workspace `reqwest` is `default-features = false` with only
      `rustls-tls` (+ `gzip`, `stream`) — no native TLS, no downgrade switch.
- [ ] **NMH cap**: `MAX_MESSAGE_BYTES = 1_048_576` enforced in
      `read_message()` **before** body allocation and in `write_message()`;
      test `framing_rejects_oversized_messages` pins it.
- [ ] **NMH origins**: `install_host_manifests()` writes
      `allowed_origins` / `allowed_extensions` strictly from the user-supplied
      IDs; test `install_writes_host_manifests` validates manifest content.

## 2. FFI memory safety

- [ ] Every exported `ld_*` function is wrapped in `std::panic::catch_unwind`
      (check `crates/lombokdownload-ffi/src/lib.rs`: `ld_engine_new`,
      `ld_engine_enqueue_batch_file`, `ld_download_single`, `ld_engine_start`,
      `ld_engine_free`).
- [ ] Null guards precede any dereference; null engine returns
      `LD_ERR_INVALID_ARG` and sets `ld_last_error`
      (test `null_engine_is_rejected_without_panic`).
- [ ] Free functions exist and are documented: `ld_engine_free` (engine),
      `ld_string_free` (returned strings); `ld_last_error` is never owned by
      the caller (see [FFI_PORTING_GUIDE.md](FFI_PORTING_GUIDE.md)).
- [ ] `LdStatus` discriminants are stable (`LD_OK = 0` ... `LD_ERR_IO = 5`),
      pinned by `status_codes_are_stable` and regenerated header matches
      (`include/lombokdownload.h`).
- [ ] No Rust types cross the boundary other than the documented signatures
      (`cbindgen.toml` export list is the full surface).

## 3. Log rotation fd hygiene

- [ ] `rotate_locked()` and `close()` in `logger.rs` flush -> `sync_all()` ->
      drop the old handle **before** `open_next()` opens the new file
      (single-handle invariant; avoids Windows `os error 32`).
- [ ] Byte-threshold rotation happens before the write; entry-count rotation
      after the write (`entry_count_rotation_produces_exact_file_sizes`,
      `byte_size_rotation_never_exceeds_budget`).
- [ ] Sequence scan (`next_sequence()`) prevents overwriting previous logs on
      restart (`restart_does_not_overwrite_previous_logs`).
- [ ] Concurrency: one `Mutex` guard per write, zero lost lines under 8
      threads (`concurrent_writers_never_lose_lines`).

## 4. Resume correctness

- [ ] `.ldmeta` save = tmp write -> `sync_all()` -> (Windows: remove target)
      -> rename -> best-effort dir sync (`metadata.rs::save`); no leftover
      `.tmp` after success (`atomic_save_then_load_roundtrip`).
- [ ] Corrupt JSON leads to `remove_files()` + fresh start, never a partial
      resume (`corrupted_json_is_reported` + engine `download_core` path).
- [ ] Resume validates ETag/Last-Modified against a fresh probe and raises
      `ServerFileChanged`; on-disk length must equal `total_size`
      (`try_resume` in engine.rs; test `c_etag_change_triggers_safe_restart`).
- [ ] Every resumed segment request carries `If-Range`
      (ETag preferred, Last-Modified fallback).
- [ ] `.ldmeta` removed only after truncate-to-size + `sync_all` + optional
      SHA-256 verification (`finish_download`; test
      `b_disconnect_then_resume_succeeds`).

## 5. Dependency audit

- [ ] `cargo deny check` passes: license allow-list in `deny.toml` (MIT,
      Apache-2.0, BSD-2/3, ISC, Unicode-3.0 + documented exceptions MPL-2.0
      for cbindgen, Apache-2.0 WITH LLVM-exception for target-lexicon,
      CDLA-Permissive-2.0 for webpki-roots) — see
      [LIBRARIES.md](LIBRARIES.md).
- [ ] `cargo audit` (weekly in security.yml) reports no open CVEs;
      `ignore = []` in `deny.toml` stays empty.
- [ ] SBOM generated (CycloneDX job) and uploaded.
- [ ] New dependencies are justified in the PR description and reuse existing
      workspace versions (`workspace.dependencies`), not ad-hoc versions.

## 6. i18n parity gate

- [ ] `cargo test -p lombokdownload-core --test i18n_completeness` passes:
      17 Fluent ids and 22 `_locales` keys per language, identical `$var` /
      placeholder sets, non-empty values, RTL metadata for `ar`
      (see [I18N_GUIDE.md](I18N_GUIDE.md)).
- [ ] New languages are registered in `AVAILABLE_LANGUAGES` **and** the
      `load_bundle()` match arm; a language present in `crates/lombokdownload-core/locales/` but missing
      from the match arm cannot load.

## 7. CI workflow hygiene

- [ ] Every `uses:` in `.github/workflows/*.yml` is pinned to a full
      40-character commit SHA with a version comment.
- [ ] Every job declares explicit least-privilege `permissions`; only
      `publish-release` (contents: write) and CodeQL (security-events: write)
      / PyPI trusted publishing (id-token: write) elevate.
- [ ] Dependabot covers cargo, github-actions, npm and pip.
- [ ] CI runs on the 3-OS matrix and includes fmt, clippy `-D warnings`,
      tests, the i18n gate, py/node/ffi builds and the C example link.

## 8. Packaging honesty

- [ ] No invented hashes: Scoop `hash` and winget `InstallerSha256` carry the
      explicit `SET-BY-RELEASE-WORKFLOW-ON-FIRST-PUBLISH` marker until the
      first real artifact exists (TD-014); Homebrew `revision` is corrected
      from the real commit at tag time (TD-015).
- [ ] Release artifacts include `SHA256SUMS.txt` generated by release.yml
      over all uploaded archives.
- [ ] Extension zips bundle `extensions/shared/` into each extension (the
      `shared/` import path used by `background.js` / `popup.html`).

## 9. Release hygiene

- [ ] `CHANGELOG.md` `[Unreleased]` section moved into the versioned release
      entry before tagging.
- [ ] Workspace version bumped (if the release changes it) and tags follow
      `v*.*.*` (triggering release.yml, then publish-registries.yml on the
      GitHub `release published` event — see
      [GOVERNANCE.md](../GOVERNANCE.md)).
- [ ] Registry publish order respects dependencies: core -> ffi -> py ->
      node -> cli -> nmh.
- [ ] No benchmark or performance claim in release notes without a recorded
      measurement ([BENCHMARKS.md](BENCHMARKS.md) discipline).

## 10. Anti-stub sweep

- [ ] `grep -rn "todo!\|unimplemented!" crates/` returns nothing.
- [ ] No `let _ =` swallowing a non-trivial `Result` without a comment.
- [ ] `docs/PROGRESS.md` claims match reality: every `VERIFIED` row names its
      verification command; anything unproven stays `NOT_STARTED` /
      `IN_PROGRESS` / `PENDING_RUN`.
