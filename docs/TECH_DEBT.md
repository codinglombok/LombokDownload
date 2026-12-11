# TECH DEBT — Living Document

> **[LIVING DOC]** Initialized in Stage 0 and MUST be updated at the end of
> every execution stage with technical compromises or design limitations
> discovered during that stage.

| ID | Module | Description | Impact / Risk | Target Resolution |
| --- | --- | --- | --- | --- |
| TD-001 | workspace | `rust-toolchain.toml` pins `channel = "stable"` rather than an exact toolchain version; builds may drift between CI and local environments until CI (Stage 6) fixes one version. | Low — reproducibility of builds across environments. | Stage 6 (CI matrix pins the toolchain) |
| TD-002 | workspace | `cargo-deny` is run from a locally downloaded prebuilt binary (`0.18.9`) and not yet wired into CI; license/advisory enforcement is manual until Stage 6. | Low — CI enforcement missing. | Stage 6 (security.yml) |
| TD-003 | workspace | Microsoft Windows / macOS specific code paths cannot be executed in this Linux-only sandbox; they will be compile-verified here but their runtime behavior is only verified by the OS matrix in CI (Stage 6). | Medium — platform-specific behavior (Windows registry NMH install, Windows file locking during log rotation) unproven until CI runs. | Stage 6 (ci.yml matrix) |
