# ADR-001: Rust Core Behind a Stable C ABI

- **Status:** Accepted
- **Date:** 2026-12-11 (Stage 2, commit `f96c596`)

## Context

LombokDownload needs to be consumable from more languages than Rust offers:
the browser Native Messaging Host must be a process, the CLI must be a binary,
and external integrators asked for C/C++, Go, C#, Dart and Swift access.
Multi-language bindings built natively for every ecosystem (PyO3, napi, JNI,
...) each duplicate engine logic or force one binding to be the "real" one.
At the same time, the engine is security-sensitive: a panic unwinding across
an FFI boundary is undefined behavior, and every binding must share exactly
the same security defaults (SSRF guards, rustls TLS, filename sanitization).

## Decision

1. `lombokdownload-core` is the single engine; every frontend is a thin
   adapter over it. No business logic lives in bindings.
2. `lombokdownload-ffi` exposes a **minimal, frozen C ABI** of seven functions
   (`ld_engine_new`, `ld_engine_enqueue_batch_file`, `ld_download_single`,
   `ld_engine_start`, `ld_engine_free`, `ld_string_free`, `ld_last_error`)
   with `LdStatus` codes `LD_OK = 0` ... `LD_ERR_IO = 5` as the universal
   error channel.
3. **Panic safety:** every exported function body runs inside
   `std::panic::catch_unwind`; a panic becomes `LD_ERR_PANIC` (or a `NULL`
   engine) instead of crossing the boundary.
4. **Error transport:** errors are strings in a **thread-local** slot returned
   by `ld_last_error()`, valid until the next `ld_*` call on the same thread;
   no Rust types cross the boundary, strings are NUL-terminated UTF-8.
5. **Ownership is explicit:** the engine handle is freed by `ld_engine_free`,
   library-returned strings by `ld_string_free`; caller-passed strings are
   borrowed. Documented in docs/FFI_PORTING_GUIDE.md.
6. The header is **generated**, not hand-written: cbindgen (build-dependency,
   configured in `cbindgen.toml`, executed by `build.rs`) emits
   `include/lombokdownload.h`; the build keeps the previous header if
   generation fails, and CI compiles `examples/example.c` against it.
7. Each binding owns its async runtime: the FFI handle builds a dedicated
   multi-thread tokio runtime; Python uses `py.allow_threads` around
   `block_on`; Node runs on the napi-managed runtime; the NMH host builds its
   own runtime. Higher-level convenience bindings (PyO3 `LombokDownloader`,
   napi `Downloader`) sit on top of the core directly — the C ABI serves
   consumers outside the Cargo workspace.

## Consequences

- Positive: one engine, one security posture, n-language reach with O(1)
  adapters; the ABI surface is small enough to audit in one page and pinned
  by a unit test (`status_codes_are_stable`).
- Positive: the generated header cannot drift from the Rust signatures, and
  CI proves it compiles (`gcc example.c` step in ci.yml).
- Negative: the C surface is less expressive than the Rust API — pause/resume
  and task snapshots are not exported in v0.1.0; new capabilities must be
  added as new functions to keep old signatures stable.
- Negative: thread-local error strings mean multi-threaded C callers must
  read `ld_last_error()` immediately after the failing call on the same
  thread.
- Neutral: cbindgen adds an MPL-2.0 build-time dependency — accepted in
  `deny.toml` with an explanatory comment (file-level copyleft, not linked
  into binaries).

## Alternatives considered

- **Per-language native bindings only, no C ABI** — rejected: C is the
  lingua franca; without it, Go/C#/Dart/Swift consumers would need
  unmaintained per-language ports, and each port re-implements error and
  memory rules.
- **Stable Rust ABI (`extern "Rust"`)** — rejected: not a stable contract;
  `extern "C"` is the only portable choice.
- **Hand-written header** — rejected: drift between header and code was a
  proven failure mode in similar projects; generation plus a CI compile step
  is cheaper than review discipline.
- **IPC/daemon instead of in-process library** — rejected: adds a process
  lifetime, protocol, and security surface; the only inter-process protocol
  this project ships is the browser Native Messaging Host, which the
  architecture requires.
