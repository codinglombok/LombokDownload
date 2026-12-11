# Threat Model

Scope: LombokDownload v0.1.0 — the core engine, the rotating logger, the
resume metadata, the batch parser, the Native Messaging Host, the browser
extensions and the CLI. The attacker model assumes a **malicious or
compromised HTTP server** (URLs and headers are attacker-controlled), a
**malicious batch file author**, and for the browser surface a **non-allowlisted
web page** trying to pivot into the local network. We do not assume a
compromised browser process or a compromised OS.

Trust anchors: the user who launches processes, the browser extension allow
list installed by `lombokdownload-nmh install`, and the rustls root store
(webpki-roots).

## STRIDE per component

Each row names the mitigation that is actually implemented in code — not a
recommendation, a fact.

### Download engine (`crates/lombokdownload-core/src/engine.rs`, `security.rs`, `segmenter.rs`)

| Threat | Scenario | Mitigation implemented |
| --- | --- | --- |
| **S**poofing | Attacker serves a different file on resume than the one already on disk | `try_resume()` compares the fresh probe's `ETag` (fallback `Last-Modified`) with the `.ldmeta` values and raises `ServerFileChanged` on mismatch; every resumed segment request carries `If-Range` |
| **T**ampering | Corrupted bytes cross the wire undetected | Optional but fully wired SHA-256 verification (`sha256_file()` in `engine.rs`, `ChecksumMismatch` on failure); batch `sha256` column and `--sha256` flag feed the same check |
| **R**epudiation | Downloads happen without a trace | `RotatingLogger` records every event (`SUCCESS`/`FAILED`/`RESUMED`/`RESTARTED`/`RETRY`/`INFO`) with timestamp, URL and error; the logger is attached via `attach_logger()` |
| **I**nformation disclosure | SSRF: a public URL makes the client fetch internal services | Four layers: `validate_url_security()` scheme allow-list (`http`/`https` only), `is_private_ip()` literal rejection, `SsrfResolver` DNS-resolution guard, `ssrf_redirect_policy()` per-hop redirect validation (max 10 hops) |
| **D**enial of service | Hostile server keeps connections half-open, or huge headers/bodies exhaust memory | Client-level `connect_timeout` 30 s and `read_timeout` 120 s; bounded retry budgets (`max_retries_per_segment`/`max_retries_per_file`, default 5); chunks are streamed (`resp.chunk()`), never buffered whole; the batch queue caps concurrent files (Semaphore, default 3, `1..=16`) |
| **E**levation of privilege | Segment worker panics or aborts leave inconsistent state | `SharedSegments::record_error()` aborts all workers with `Aborted`; a worker panic is caught by the `JoinSet` join error path and converted into a failed outcome; progress is always persisted to `.ldmeta` before returning an error |

### Rotating logger (`crates/lombokdownload-core/src/logger.rs`)

| Threat | Scenario | Mitigation implemented |
| --- | --- | --- |
| **S**poofing | Attacker-controlled filename/URL forges additional log fields | `sanitize_field()` replaces `|`, `\n`, `\r`, `\t`, NUL, so one event is always exactly one line with eight fields (`format_entry()`) |
| **T**ampering | Concurrent writers interleave and corrupt lines | All writes go through one `Mutex<LoggerInner>`; the concurrency test proves 400 lines from 8 threads with zero loss |
| **R**epudiation | Log claims a file was verified when it was not | Status words are emitted only at the code paths that justify them (e.g. `SUCCESS` only after sync and optional checksum) |
| **I**nformation disclosure | Log grows unbounded and fills the disk | Rotation on `max_entries` and/or `max_bytes` (`LogRotationConfig`); rotation closes the old handle (flush + `sync_all` + drop) before opening `lombokdownload_YYYYMMDD_NNN.txt` with the next sequence — no fd leak, no Windows `os error 32` |
| **D**oS | Unbounded sequence scan | `next_sequence()` reads one directory listing per open, no recursion |
| **E**levation | Log write in attacker-controlled directory | The log directory is a user-chosen path (`--log-dir` / `log_dir`), created with `create_dir_all()`; no path components come from the network |

### Resume metadata (`crates/lombokdownload-core/src/metadata.rs`)

| Threat | Scenario | Mitigation implemented |
| --- | --- | --- |
| **S**poofing | Hand-crafted `.ldmeta` claims different server state | Resume validates against a **fresh probe**, not against the file itself: validator mismatch -> `ServerFileChanged`, size mismatch or missing/short file -> `Ok(None)` (safe restart), `used_range = false` -> restart |
| **T**ampering | Crash during save leaves a half-written state | Atomic write-then-rename: `.ldmeta.tmp` -> `sync_all()` -> rename (Windows: remove target first); corrupt JSON on load triggers `DownloadMetadata::remove_files()` and a fresh start, never a partial resume |
| **R**epudiation | Unknown who changed the state | `created_at` / `updated_at` UTC timestamps are refreshed by the periodic saver (500 ms tick) |
| **I**nformation disclosure | `.ldmeta` leaks URLs or paths it should not have | The file stores only the URL, the resolved output path and validator headers — nothing else |
| **D**oS | Exploding segment vectors | `try_steal()` growth is bounded by `MIN_STEAL_BYTES = 256 KiB`; the vector only grows when real work is split |
| **E**levation | `.ldmeta` path used to write outside the download dir | The path is derived from the already-validated output path (`meta_path_for()` appends `.ldmeta`), and the output path itself passed `resolve_safe_output_path()` |

### Batch parser (`crates/lombokdownload-core/src/batch_parser.rs`)

| Threat | Scenario | Mitigation implemented |
| --- | --- | --- |
| **S**poofing | Non-HTTP scheme smuggled in (`file://`, `ftp://`) | `validate_basic_url()` accepts only `http`/`https`; everything else is `BatchParseError` with the line number |
| **T**ampering | Malformed CSV rows silently truncated | `flexible = false` (RFC 4180 strictness): a record not matching the header width is an error; sha256 must be 64 hex chars; `connections` must be `1..=32` |
| **R**epudiation | Which line failed? | Every error carries the exact 1-based `line` number (`.csv` counts the header as line 1) |
| **I**nformation disclosure | File paths in the CSV escaping the output dir | Filenames/subdirs are later sanitized by `sanitize_filename()` and `resolve_safe_output_path()`; the parser itself never touches the filesystem |
| **D**oS | Million-line batch files | Parsing is linear and allocation-proportional; execution is still bounded by the Semaphore queue |
| **E**levation | Not applicable (pure parser) | — |

### Native Messaging Host (`crates/lombokdownload-nmh`)

| Threat | Scenario | Mitigation implemented |
| --- | --- | --- |
| **S**poofing | Unregistered extension (or a web page) talks to the host | The browser launches the host only for extensions listed in `allowed_origins` (Chrome) / `allowed_extensions` (Firefox), written by `install_host_manifests()` with the user-supplied IDs; the host itself never accepts network connections — it is stdio only |
| **T**ampering | Oversized frames allocate unbounded memory | `MAX_MESSAGE_BYTES = 1_048_576` (1 MiB) enforced in `read_message()` and `write_message()` **before** the body is read, both directions |
| **R**epudiation | Unknown which request caused what | Every response echoes `requestId`; errors are JSON-RPC-style with codes `-32601`/`-32602`/`-32603`/`-32700` |
| **I**nformation disclosure | `get_status` leaks filesystem layout | The snapshot contains task ids, URLs and output paths of tasks the browser itself enqueued; no arbitrary file reads exist in the method table (`handle_message()`) |
| **D**oS | Frame storms or unknown methods | One dispatch per frame, explicit method table, everything else errors; the engine queue is bounded; malformed JSON yields `-32700` without crashing the run loop |
| **E**levation | `enqueue_batch` with `path` reads arbitrary local files | Reading a batch file is limited to parsing it as a download list — it cannot execute content; the host process runs with the user's normal privileges and no extra capabilities |

### Browser extensions (`extensions/chromium`, `extensions/firefox`, `extensions/shared`)

| Threat | Scenario | Mitigation implemented |
| --- | --- | --- |
| **S**poofing | Page claims a download should be intercepted | Interception triggers only on real `downloads.onCreated` events of the browser download manager (`background.js`), filtered by `LdIntercept.shouldIntercept()` |
| **T**ampering | Hostile page influences which URLs are downloaded | Only `http(s)` URLs pass `shouldIntercept()`; default exclusion lists (17 extensions, 7 domains in `exclusion.js`) plus user exclusions; the grabber (`grabber.js` `collectLinks()`) de-duplicates and restricts to absolute `http(s)` links |
| **R**epudiation | Silent hand-offs | Every hand-off is logged to the console (`console.info`/`console.warn`) and visible in the popup queue status |
| **I**nformation disclosure | Page reads internal state | The page has no access to the NMH port (extension-only permission `nativeMessaging`); the popup polls `get_status` through the extension context |
| **D**oS | Popup hammers the host | Poll interval 1.5 s; request ids reuse a single native port (`nmh-client.js` `LdNmhClient.call()`) |
| **E**levation | Injected script does more than collect links | `collectLinks()` is pure DOM reading (`a[href]`), injected via `scripting.executeScript`; MV3 popup has no inline scripts (CSP) |

### CLI (`crates/lombokdownload-cli/src/main.rs`)

| Threat | Scenario | Mitigation implemented |
| --- | --- | --- |
| **S**poofing | Output file name tricks the user into executing content | Names come from `sanitize_filename()` + `resolve_safe_output_path()`; no executable bit is set, no `.exe`-style renaming ever happens |
| **T**ampering | Wrong file verified as correct | `verify` recomputes SHA-256 from disk (`sha256_file()`) and compares case-insensitively against the expected digest |
| **R**epudiation | Batch results unclear | Final summary line `batch: N succeeded, M failed of K files`; per-file progress bars via `indicatif`; activity log optional via `--log-dir` |
| **I**nformation disclosure | Private network probing by accident | `--allow-private-network` is opt-in with `default_value_t = false` |
| **D**oS | `--rate-limit` misuse | `parse_rate_limit()` accepts decimal KB/MB/GB/TB and binary KiB/MiB/GiB/TiB plus plain bytes; unknown units are a hard error, multiplication saturates |
| **E**levation | Not applicable (plain user process) | — |

## Residual risks (accepted and documented)

1. **Server ignores `If-Range`.** A server that answers `206 Partial Content`
   even when `If-Range` does not validate can serve a resume from a changed
   file; the client cannot distinguish this from correct behavior. This is a
   property of the HTTP protocol (`If-Range` is the mandated mechanism), not
   an implementation gap — see TD-007 in [TECH_DEBT.md](TECH_DEBT.md). A
   server answering `200 OK` to a ranged request *is* detected (`RangeNotSupported`
   -> single-stream fallback; `ServerFileChanged` when `If-Range` was sent).
2. **Hosts that lie about `Accept-Ranges`.** A server that advertises
   `Accept-Ranges: bytes` but then fails ranged requests is not trusted
   further: the failed ranged GET either surfaces `RangeNotSupported` (falling
   back to a single open-ended stream, test (g)) or fails the download with a
   persisted `.ldmeta` for a later retry. The probe result is never assumed
   after the first contradiction.
3. **DNS rebinding.** A hostname alternating between public and private
   answers is covered: every resolution the client performs goes through
   `SsrfResolver`, which refuses private answers at connection time — this is
   exactly why validation happens in the resolver layer in addition to
   `validate_url_security_resolved()`.
4. **Trust in the browser extension ID allowlist.** The NMH host trusts
   whatever extension IDs the user passed to
   `lombokdownload-nmh install --chrome-id/--firefox-id`. If a user registers
   an attacker-chosen ID, that extension can enqueue downloads. This is the
   browser's own native-messaging trust model — the host cannot verify intent,
   only identity.
5. **`enqueue_batch` file access.** The host reads the batch file named in the
   request (`params.path`) with the user's privileges. A compromised
   allowlisted extension can therefore parse arbitrary readable files as
   batch lists (it cannot exfiltrate their contents through the NMH
   responses, which only carry counts and task snapshots).
6. **TLS trust is root-store trust.** Certificate-level attacks (a malicious
   CA in the system) are out of scope; rustls with webpki-roots defines the
   anchor set.

## Non-threats (impossible by design)

- **TLS stripping by configuration.** There is no option to disable rustls or
  enable a native/legacy TLS backend: the workspace builds `reqwest` with
  `default-features = false` and only `rustls-tls`. A user cannot be tricked
  into "turning TLS off" because no such switch exists; and `http://` is only
  used when the user explicitly hands over an `http://` URL.
- **Executables renamed into system paths.** Output paths always resolve
  inside the user-chosen download directory (`resolve_safe_output_path()`
  canonical-prefix defense); there is no code path that writes outside it.
- **Panic propagation across the FFI boundary.** Every `ld_*` function runs
  under `catch_unwind` and returns `LD_ERR_PANIC` instead of unwinding into
  C/C++/Go/C#/Dart/Swift frames.
- **NMH memory exhaustion by framing.** The 1 MiB cap is enforced on the
  length prefix before any body allocation; `write_message()` refuses
  oversized payloads on the host side as well.
