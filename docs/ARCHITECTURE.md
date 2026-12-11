# Architecture

This document maps the real code of LombokDownload, crate by crate, and
explains the runtime behavior of the engine: the download state machine, the
bounded batch queue, work-stealing, rate limiting, the rotating logger, the
atomic resume metadata, the SSRF defenses, and the task registry. Every
function and constant named here exists in the referenced source file.

## Crate map

The workspace (`Cargo.toml`, resolver = "2", version `0.1.0`, edition 2021)
has six members. Dependencies point inward only: every crate depends on
`lombokdownload-core`; nothing in the workspace depends on the frontends.

| Crate | Role | Key entry points |
| --- | --- | --- |
| `crates/lombokdownload-core` | Engine library: everything that is not an interface | `DownloadEngine`, `DownloadConfig`, `DownloadMetadata`, `RotatingLogger`, `I18n` |
| `crates/lombokdownload-cli` | Command line binary `lombokdownload` | `get` / `batch` / `resume` / `verify` subcommands (`src/main.rs`) |
| `crates/lombokdownload-nmh` | Native Messaging Host binary + protocol library | `read_message` / `write_message` / `handle_message` / `install_host_manifests` (`src/lib.rs`), `run` / `install` (`src/main.rs`) |
| `crates/lombokdownload-ffi` | Stable C-ABI shared/static library | `ld_engine_new`, `ld_download_single`, `ld_engine_enqueue_batch_file`, `ld_engine_start`, `ld_engine_free` |
| `crates/lombokdownload-py` | Python binding (PyO3 + maturin) | `lombokdownload._native.LombokDownloader` |
| `crates/lombokdownload-node` | Node.js binding (napi-rs) | `Downloader` class (`download`, `downloadBatchFile`, `resume`, `taskSnapshot`, ...) |

Browser extensions (`extensions/chromium`, `extensions/firefox`) are pure
JavaScript and talk to the NMH binary; `extensions/shared/` holds the code
both bundles use (`nmh-client.js`, `exclusion.js`, `grabber.js`) plus the
WebExtension `_locales` catalogs.

## Core modules

`crates/lombokdownload-core/src/lib.rs` re-exports the public API; the modules
are:

| Module | Responsibility |
| --- | --- |
| `config.rs` | `DownloadConfig` + `LogRotationConfig` with strict validation. Constants: `DEFAULT_MAX_CONCURRENT_FILES = 3`, `MAX_CONCURRENT_FILES_LIMIT = 16`, `DEFAULT_SEGMENTS_PER_FILE = 4`, `SEGMENTS_PER_FILE_LIMIT = 32`, `DEFAULT_QUEUE_DELAY_MS = 200`, `DEFAULT_REQUEST_DELAY_MS = 250`, `DEFAULT_MAX_RETRIES = 5`. |
| `error.rs` | `DownloadError` (thiserror): `Network`, `Io`, `Http { status, url }`, `RangeNotSupported`, `ServerFileChanged`, `ChecksumMismatch`, `PathTraversalAttempt`, `SsrfBlocked`, `BatchParseError { line, message }`, `LogRotationError`, `InvalidConfig`, `Json`, `InvalidUrl`, `Aborted`, `UnknownTask`. `is_retryable()` is true for `Network` and `Http 429/503`. |
| `security.rs` | `sanitize_filename()`, `resolve_safe_output_path()`, `is_private_ip()`, `validate_url_security()`, `validate_url_security_resolved()`, `WINDOWS_RESERVED` (22 names), `MAX_FILENAME_LEN = 200`, fallback name `download.bin`. |
| `batch_parser.rs` | `parse_txt_batch()` / `parse_csv_batch()` producing `BatchEntry { url, filename, subdir, sha256, connections, line_number }` with 1-based line numbers on every error. |
| `segmenter.rs` | `probe_file()` (HEAD, then 1-byte ranged GET fallback), `FileProbe`, `plan_segments()`, `parse_content_range_total()`, `parse_content_disposition()` (incl. RFC 5987), `percent_decode_str()`, `SharedSegments` (stealing table + abort flag), `TokenBucket`, `MIN_STEAL_BYTES = 256 KiB`. |
| `engine.rs` | `DownloadEngine` (clonable), `DownloadRequest`, `DownloadOutcome`, `FileOutcome`, `BatchSummary`, `TaskInfo`/`TaskStatus`, the segment worker, `try_steal()`, `ssrf_redirect_policy()`, `SsrfResolver`. |
| `metadata.rs` | `DownloadMetadata`, `SegmentState`, `META_FORMAT_VERSION = 1`, atomic `save()` / `load()` / `remove_files()`. |
| `logger.rs` | `RotatingLogger`, `LogEntry`, `format_entry()`, `fmt_speed()`, field sanitization. |
| `timefmt.rs` | Dependency-free UTC formatting via Howard Hinnant's `civil_from_days` algorithm: `now_utc()`, `format_utc()`, `now_utc_date()`. |
| `i18n.rs` | `I18n::new()` / `.t()`, `AVAILABLE_LANGUAGES` (12 languages), `normalize()`, `text_direction()`, `detect_system_locale()`; translations embedded with `include_str!` at compile time. |

## Download state machine

One `DownloadEngine::download()` call (`engine.rs`) runs this pipeline. The
same flow is reachable through every binding, the CLI and the NMH host.

```mermaid
stateDiagram-v2
    [*] --> Validating: download(DownloadRequest)
    Validating --> Probing: validate_url_security_resolved()
    Validating --> Failed: SsrfBlocked / InvalidUrl
    Probing --> Planning: probe_file() HEAD + ranged GET
    Planning --> PlanningMeta: resolve_safe_output_path()
    Planning --> Failed: PathTraversalAttempt
    PlanningMeta --> CheckingMeta: .ldmeta exists?
    CheckingMeta --> Resuming: validators + size match, used_range
    CheckingMeta --> Fresh: state unusable (RESTARTED)
    Resuming --> Workers: If-Range on every segment
    Fresh --> Workers: plan_segments() + preallocate set_len()
    Workers --> Stealing: segment finished early
    Stealing --> Workers: try_steal() splits upper half (>= 256 KiB)
    Workers --> Retrying: transient error / 429 / 503
    Retrying --> Workers: exponential backoff (request_delay_ms)
    Workers --> Finishing: all segments completed
    Resuming --> Restarting: ServerFileChanged
    Restarting --> Fresh: .ldmeta removed, fresh start
    Finishing --> Verified: truncate to size + sync_all + optional SHA-256
    Verified --> Cleanup: DownloadMetadata::remove_files()
    Cleanup --> [*]: DownloadOutcome
    Failed --> [*]: DownloadError
```

Key implementation facts behind the diagram:

- **Probe.** `probe_file()` first sends `HEAD` and reads `Accept-Ranges`,
  `Content-Length`, `ETag`, `Last-Modified` and `Content-Disposition`. When
  the server rejects or ignores `HEAD`, a `GET` with `Range: bytes=0-0`
  answers both questions at once via `Content-Range: bytes 0-0/<total>`.
  `parse_content_range_total()` and `parse_content_disposition()` (with RFC
  5987 `filename*=UTF-8''...` decoding) extract the values.
- **Plan.** `plan_segments(total_size, k)` splits the file into `k` contiguous
  inclusive ranges, distributing the remainder to the first segments; the
  segment count is `req.connections` or `cfg.segments_per_file`, clamped into
  `1..=32`. When the server declares no total size or no range support, the
  download becomes a single open-ended stream (`end = u64::MAX`).
- **Preallocate.** Before any worker starts, the output file is created with
  `set_len(total)` so each segment can write in place at its own offset.
- **Merge.** `finish_download()` re-checks the file length, truncates to the
  exact size, calls `sync_all()`, optionally verifies SHA-256
  (`sha256_file()` in `engine.rs`), and only then removes the `.ldmeta`
  files — the crash-window between "last byte" and "cleanup" is covered by
  `try_resume()` noticing `meta.is_complete()`.
- **Fallback.** A server that announced range support but answers `200 OK` on
  a ranged GET (without `If-Range` having failed) is retried as a
  single-stream download; the worker reports `RangeNotSupported`, and
  `download_fresh()` re-plans with one open-ended segment.

## Bounded batch queue

`DownloadEngine::download_batch()` spawns one task per `BatchEntry` into a
`tokio::task::JoinSet`. Concurrency is bounded by an internal
`tokio::sync::Semaphore` sized `max_concurrent_files` (default `3`, range
`1..=16`); each task acquires one permit **before** touching the network.

```mermaid
flowchart LR
    subgraph batch["download_batch(entries)"]
        EN["BatchEntry list"] --> SPAWN["JoinSet::spawn per entry"]
        SPAWN --> SEM["Semaphore(3)<br/>acquire_owned()"]
        SEM --> PACE["queue_delay_ms (200) + jitter 0..250 ms"]
        PACE --> CORE["download_core()"]
        CORE -->|Ok| DONE["FileOutcome success"]
        CORE -->|429 / 503 / network| BACK["attempt += 1<br/>backoff = request_delay_ms (250)<br/>x 2^min(attempt, 6) + jitter"]
        BACK -->|attempt <= max_retries_per_file (5)| CORE
        BACK -->|budget exhausted| FAIL["FileOutcome error"]
    end
    SEM -.->|"1..=16 permits"| PERMITS["running downloads"]
```

Details that matter:

- **Pacing** is jittered on purpose (anti thundering-herd): the queue delay is
  `queue_delay_ms + rand(0..250)`. Setting `queue_delay_ms = 0` disables
  pacing entirely — the integration tests use this to assert the concurrency
  bound deterministically.
- **Per-file backoff** happens in the batch task (`is_retryable()` errors only),
  while **per-segment backoff** happens inside the segment worker with the
  same exponential formula; a segment additionally honors a numeric
  `Retry-After` header on 429/503, capped at 60 seconds.
- **Results** are collected from `join_next()`; panicking batch tasks become
  failed `FileOutcome`s instead of crashing the engine, and the summary is a
  `BatchSummary { total, succeeded, failed, results }`.

## Work-stealing

Segments are tracked in `SharedSegments { segs, aborted, first_error }`; the
`segs` vector is the single source of truth shared by all workers and the
periodic metadata saver. A worker that finished its own segment does not
retire while other segments still have work:

1. `try_steal()` (`engine.rs`) scans for the active segment with the most
   bytes remaining — candidates must be incomplete, non-open-ended
   (`end != u64::MAX`), and have more than `MIN_STEAL_BYTES = 256 * 1024`
   remaining (saturating math tolerates `current == end + 1`).
2. The victim keeps its lower half; its `end` shrinks to `new_start - 1`, and
   a new segment covering the upper half is appended to the table. Contiguity
   is preserved: `victim.end + 1 == new.start`, exactly as asserted by the
   unit test `steal_splits_victim_and_appends_worker_segment`.
3. The stealing worker re-enters its loop with the new segment index. If a
   response chunk straddles the boundary after a steal, the chunk is
   truncated at `end` — the next owner of the tail range fetches the rest.

The 256 KiB floor keeps steal churn proportionate: stealing never splits a
segment smaller than half a megabyte's worth of potential benefit, and
`try_steal()` returns `None` once nothing is worth stealing, letting idle
workers exit cleanly.

## Token-bucket rate limiting

`TokenBucket` (`segmenter.rs`) implements a byte-per-second limiter with burst
capacity equal to one second of bandwidth. `acquire(n)` refills the bucket by
elapsed wall time, subtracts the request when tokens suffice, and otherwise
sleeps exactly the computed shortfall and retries. Two independent limiter
levels compose multiplicatively:

- **Global** — `cfg.global_rate_limit_bps` creates one bucket per engine,
  shared by every file and segment (`EngineInner.global_limiter`).
- **Per file** — `cfg.per_file_rate_limit_bps` creates one bucket per
  download inside `run_workers()`; all segments of that file share it.

Both buckets are acquired per chunk (per-file first, then global), so a
`per_file_rate_limit_bps = 32 * 1024` limit genuinely throttles a download to
32 KiB/s — integration test (h) asserts the wall-clock effect. Rate limits are
optional; both default to unlimited (`None`).

## Rotating logger lifecycle

`RotatingLogger` (`logger.rs`) appends one line per event in the fixed format
`[TIMESTAMP_UTC] | STATUS | HTTP_CODE | BYTES | AVG_SPEED | FILENAME | URL |
ERROR_MSG` (eight pipe-separated fields; `|`, newlines, tabs and NUL inside
fields are neutralized by `sanitize_field()` so the line format cannot be
spoofed).

```mermaid
flowchart TB
    LOG["logger.log(entry)"] --> FMT["format_entry() + sanitize_field()"]
    FMT --> OPENQ{"writer open?"}
    OPENQ -->|no| OPEN["open_next():<br/>scan dir for next seq -><br/>lombokdownload_YYYYMMDD_NNN.txt"]
    OPENQ -->|yes| BYTES{"max_bytes reached?<br/>(pre-check before write)"}
    BYTES -->|yes| ROTATE
    BYTES -->|no| WRITE
    ROTATE["rotate_locked():<br/>flush -> sync_all -> drop old handle"] --> OPEN
    OPEN --> WRITE["write_all(line + newline) + flush"]
    WRITE --> COUNT{"entries >= max_entries?"}
    COUNT -->|yes| ROTATE
    COUNT -->|no| DONE["done (no line lost)"]
```

The invariant that makes this safe everywhere (including Windows, where a
second open of a locked file fails with `os error 32`):

- Rotation happens on **either** threshold: the entry-count check runs *after*
  the write (so files contain exactly `max_entries` lines), the byte-budget
  check runs *before* the write (so files never exceed their budget unless a
  single line alone is bigger).
- `rotate_locked()` and `close()` both `flush()`, then `sync_all()`, then let
  the taken `File` **drop** — the old handle is fully closed before
  `open_next()` touches the filesystem. There is never a moment with two
  handles on log files.
- Sequence numbers are discovered by scanning `{base}_*_{NNN}.txt` on every
  open (`next_sequence()`), so a restart continues at `_002` instead of
  overwriting history.
- The unit tests prove the guarantees: 25 entries at `max_entries = 10`
  produce exactly three files (10/10/5 lines), the byte-budget rotation never
  exceeds its budget, eight concurrent writer threads lose zero lines, and a
  restart does not overwrite previous logs.

## Atomic resume metadata

`DownloadMetadata::save()` (`metadata.rs`) implements crash-safe persistence
for `<output>.ldmeta`:

```mermaid
flowchart LR
    SNAP["snapshot segments"] --> TMP["write JSON to<br/><file>.ldmeta.tmp"]
    TMP --> SYNC["f.sync_all()"]
    SYNC --> REN["rename tmp -> .ldmeta<br/>(Windows: remove target first)"]
    REN --> DIR["best-effort dir sync"]
    DIR --> OK["state is complete-or-previous"]
```

- A power loss or `kill -9` between any two steps leaves either the previous
  complete `.ldmeta` or the new complete one — never a truncated file. The
  tmp handle is dropped (closed) before the rename.
- On Windows, `rename()` fails when the destination exists, so the existing
  target is removed first; on Unix the rename is atomic either way.
- `load()` reports corrupted JSON (`DownloadError::Json`); the engine reacts
  by deleting the state and restarting from scratch rather than resuming from
  untrusted data.
- The schema itself (all fields, `version = 1`, `SegmentState` with
  `u64::MAX` open-ended ends) is specified in [PROTOCOL_SPEC.md](PROTOCOL_SPEC.md).

## SSRF defense layers

Four independent layers, all active by default (`allow_private_network =
false`):

1. **URL validation** — `validate_url_security()` (`security.rs`) allows only
   `http`/`https` and rejects private/loopback/link-local/CGNAT/benchmark IP
   literals (`is_private_ip()` handles IPv4, IPv6, and IPv4-mapped IPv6).
2. **Resolved validation** — `validate_url_security_resolved()` resolves
   hostnames with `tokio::net::lookup_host` and rejects any answer in a
   private range before a request is built.
3. **DNS resolver** — `SsrfResolver` (`engine.rs`, implements
   `reqwest::dns::Resolve`) re-checks every resolution the client performs;
   even if a hostname briefly resolves to a private address (DNS rebinding),
   the connection is refused.
4. **Redirect policy** — `ssrf_redirect_policy()` (custom
   `reqwest::redirect::Policy`) validates scheme and host on **every**
   redirect hop and stops after 10 redirects, so a public URL cannot bounce
   into the internal network.

The detailed STRIDE analysis and the residual risks (for example a server
that ignores `If-Range`) live in [THREAT_MODEL.md](THREAT_MODEL.md).

## Task registry and runtime concurrency

Every download — single or batch — registers a `TaskRecord` in the engine
(`register_task()`), assigned a sequential `u64` id. `TaskInfo { id, url,
status, bytes_done, total_bytes, output_path, error }` snapshots are exposed
by `task_snapshot()` and surfaced by `get_status` in the NMH host, the CLI
progress bars (`poll_until_done()` polls every 100 ms) and the bindings'
`task_snapshot()` / `taskSnapshot()`.

- **States** (`TaskStatus`): `Queued` -> `Running` -> (`Paused` <->) ->
  `Completed` | `Failed`. `pause_task()` sets a per-task `AtomicBool` that
  segment workers poll between chunks (200 ms sleep), so a pause is graceful
  and state remains persisted; `resume_task()` clears the flag.
- **Runtime concurrency** — `set_max_concurrent_files(n)` (validated
  `1..=16`) adjusts the live semaphore: increases drop spare permits back into
  the semaphore or call `add_permits()`; decreases acquire and *park* free
  permits in `EngineInner.spare_permits` so they are handed back when the
  limit grows again. Tasks already holding a permit finish first (see
  TD-005 in [TECH_DEBT.md](TECH_DEBT.md) for the deferred-cancellation caveat).
- The NMH `update_concurrency` method wires this directly to the popup's
  concurrency slider (range `1..=16` in the UI as well).

## HTTP client construction

`DownloadEngine::new()` builds one shared `reqwest::Client` per engine with:

- `user_agent: LombokDownload/<version>`,
- `connect_timeout` 30 s, `read_timeout` 120 s,
- the SSRF redirect policy and the SSRF DNS resolver described above,
- TLS from `rustls` only (workspace `reqwest` features: `rustls-tls`,
  `gzip`, `stream`; `default-features = false`).

Each frontend owns the async runtime: the CLI runs on `#[tokio::main]`, the
FFI handle builds its own multi-thread runtime per engine, the Python binding
uses a two-worker runtime with `py.allow_threads` around blocking calls, the
Node binding runs on the napi-managed tokio runtime, and the NMH host builds
its own two-worker runtime in `HostState::new()`.
