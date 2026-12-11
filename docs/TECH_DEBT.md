# TECH DEBT — Living Document

> **[LIVING DOC]** Initialized in Stage 0 and MUST be updated at the end of
> every execution stage with technical compromises or design limitations
> discovered during that stage.

| ID | Module | Description | Impact / Risk | Target Resolution |
| --- | --- | --- | --- | --- |
| TD-001 | workspace | `rust-toolchain.toml` pins `channel = "stable"` rather than an exact toolchain version; builds may drift between CI and local environments until CI (Stage 6) fixes one version. | Low — reproducibility of builds across environments. | Stage 6 (CI matrix pins the toolchain) |
| TD-002 | workspace | `cargo-deny` is run from a locally downloaded prebuilt binary (`0.18.9`) and not yet wired into CI; license/advisory enforcement is manual until Stage 6. | Low — CI enforcement missing. | Stage 6 (security.yml) |
| TD-003 | workspace | Microsoft Windows / macOS specific code paths cannot be executed in this Linux-only sandbox; they will be compile-verified here but their runtime behavior is only verified by the OS matrix in CI (Stage 6). | Medium — platform-specific behavior (Windows registry NMH install, Windows file locking during log rotation) unproven until CI runs. | Stage 6 (ci.yml matrix) |
| TD-004 | workspace | Cargo emits manifest warnings for dependencies that are declared now but only used by later stages (`fluent-bundle`, `sys-locale` → Stage 4; `cbindgen`, `napi-build`, `clap`, `indicatif`, `anyhow` → Stages 2–3). | Cosmetic — `cargo::unused_dependencies` warnings disappear as stages land; the `clippy -D warnings` gate is unaffected (it covers rustc lints, not manifest lints). | Stage 4 (last consumer lands) |
| TD-005 | core/engine | `set_max_concurrent_files` decreases only reclaim currently *free* semaphore permits; permits held by running downloads are returned when those downloads finish, and the config value shrinks immediately. | Low — a burst in progress may temporarily keep more files active than the new limit. | v0.2.0 (deferred-cancellation queue) |
| TD-006 | core/engine | `Retry-After` is honored only in its seconds form; the HTTP-date form falls back to exponential backoff. | Low — rare server configuration. | v0.2.0 |
| TD-007 | core/security | SSRF protection resolves every hostname through a custom reqwest resolver and validates redirect hops, but a server that ignores `If-Range` and answers 206 regardless cannot be detected by the engine (If-Range is the mechanism the spec mandates). | Low — documented protocol limitation, not implementation-specific. | Accepted by design (documented in docs/PROTOCOL_SPEC.md) |
| TD-008 | core/tests | The batch-concurrency proof relies on wall-clock overlap (150 ms served bodies) to observe peak concurrency exactly 3; on very slow CI runners the peak could read lower without any engine change. | Low — the hard bound (`never > 3`) is deterministic; only the parallelism proof (`== 3`) is timing-sensitive. | Stage 6 (CI tuning) |
