# Testing Strategy

How LombokDownload is tested, which suite proves what, and how to run
everything locally. The verification evidence for every stage lives in
[PROGRESS.md](PROGRESS.md); the current count at v0.1.0 is 69 tests passing in
`cargo test --workspace` (Stages 1-4 evidence) plus 4 CLI e2e and 8 NMH tests
included in the workspace run.

## The pyramid

```
        /  e2e: CLI binary, NMH spawned process  \        (slow, few)
       /   integration: engine vs test HTTP server \      (medium)
      /     unit: per-module invariants             \     (fast, many)
```

- **Unit tests** live inside each module (`#[cfg(test)] mod tests`) and pin
  pure invariants.
- **Integration tests** run the real engine against a hand-rolled local HTTP
  server — no mocking of the HTTP stack.
- **End-to-end tests** spawn the actual `lombokdownload` and
  `lombokdownload-nmh` binaries built by Cargo.
- **Gates** are cross-cutting tests that must hold for the whole repository
  (i18n completeness, clippy `-D warnings`, `cargo deny`).

## Unit tests per module

The important ones (file -> test names):

| Module | Test | Proves |
| --- | --- | --- |
| `engine.rs` | `steal_splits_victim_and_appends_worker_segment` | Stealing splits the victim's upper half, keeps file-offset contiguity |
| `engine.rs` | `steal_refuses_tiny_and_completed_segments` | `MIN_STEAL_BYTES` floor; open-ended segments are never victims |
| `engine.rs` | `dynamic_concurrency_updates_within_bounds` | `set_max_concurrent_files` accepts `1..=16`, rejects 0 and 99 |
| `engine.rs` | `engine_builds_with_defaults_and_sets_logger_none`, `engine_rejects_invalid_config` | Spec defaults (3 files, 4 segments) and config validation at construction |
| `segmenter.rs` | `segment_planning_covers_every_byte` | `plan_segments` contiguity for many (total, k) pairs incl. k > total and total 0 |
| `segmenter.rs` | `token_bucket_throttles_to_rate` | Two 400 KiB acquisitions at 400 KB/s take >= ~1 s wall time |
| `segmenter.rs` | `content_range_total_parsing`, `content_disposition_parsing` | `Content-Range` totals (`*` -> None) and RFC 5987 filename decoding |
| `logger.rs` | `entry_count_rotation_produces_exact_file_sizes` | 25 entries @ 10 -> exactly 3 files with 10/10/5 lines |
| `logger.rs` | `byte_size_rotation_never_exceeds_budget` | Byte-budget rotation never exceeds the budget; zero lines lost |
| `logger.rs` | `concurrent_writers_never_lose_lines` | 8 threads x 50 entries -> exactly 400 lines |
| `logger.rs` | `line_format_has_eight_fields` | Fixed 8-field pipe format; `|` and newlines in user data neutralized |
| `logger.rs` | `restart_does_not_overwrite_previous_logs` | Restart continues at `_002`, never overwrites |
| `logger.rs` | `speed_formatting` | `fmt_speed` human output (`B/s` to `GB/s`, `-` for unknown) |
| `metadata.rs` | `atomic_save_then_load_roundtrip` | Save leaves no `.ldmeta.tmp`, load reproduces the object, remove deletes both files |
| `metadata.rs` | `save_overwrites_existing_state_atomically` | Re-save updates state, tmp renamed away |
| `metadata.rs` | `corrupted_json_is_reported` | Broken JSON yields an error, not a partial state |
| `metadata.rs` | `remaining_math` | `remaining_bytes` / `is_complete` arithmetic incl. `u64::MAX` open-ended handling |
| `timefmt.rs` | `known_timestamps` | `format_utc` vectors: epoch, leap day 2024-02-29, `2026-12-11T00:00:00Z` = 1796947200, negative time |
| `security.rs` | `rejects_traversal_and_separators` | `..`, `/`, `\`, NUL, absolute paths, drive prefixes rejected |
| `security.rs` | `rejects_windows_reserved_names` | `CON`, `PRN`, `AUX`, `NUL`, `COM1`, `LPT9`, `con.txt`, `Com3.bak` |
| `security.rs` | `sanitizes_awkward_but_legal_names` | `<>:"|?*` and control chars replaced; trailing dots trimmed; fallback `download.bin` |
| `security.rs` | `safe_paths_stay_inside_base` | `sub/dir/file.zip` resolves under the base dir |
| `security.rs` | `rejects_private_and_non_http_urls` | Loopback/private/link-local IPv4, `[::1]`, `0.0.0.0`, `file:`, `ftp:`, `gopher:` blocked; https example allowed; `allow_private_network=true` honored |
| `security.rs` | `resolves_hostnames_for_ssrf_check` | `localhost` resolved and blocked by `validate_url_security_resolved` |
| `batch_parser.rs` | `txt_ignores_blank_and_comment_lines`, `txt_reports_offending_line_number` | `#` comments, blank lines, exact 1-based line numbers |
| `batch_parser.rs` | `csv_full_header_and_quoted_fields`, `csv_optional_columns_and_any_order`, `csv_missing_url_column_fails`, `csv_invalid_connections_and_sha_reported` | RFC 4180 quoting, column-order independence, `url` requirement, sha256/connection validation with line numbers |
| `config.rs` | `defaults_are_valid_and_match_spec`, `bounds_are_enforced` | Defaults (3/4, SSRF on) and inclusive bounds 16 / 32; log rotation thresholds |
| `error.rs` | `retryable_classes` | Only `Network` and `Http 429/503` are retryable |
| `i18n.rs` | `all_languages_translate_core_messages`, `fallback_language_is_used_for_unknown_request`, `unknown_message_returns_the_id`, `text_direction_flags_arabic`, `normalize_maps_base_languages`, `system_locale_detection_returns_available_language` | 12-language translation, deterministic `en` fallback, RTL flag, base-language mapping |
| ffi `lib.rs` | `status_codes_are_stable`, `null_engine_is_rejected_without_panic` | `LdStatus` numeric contract, null-guard path with `ld_last_error` message |

## Integration tests a-h (`crates/lombokdownload-core/tests/integration_test.rs`)

All eight run the real `DownloadEngine` against the shared test server:

| Test | Scenario |
| --- | --- |
| `a_multi_segment_download_sha256_identical` | 1 MiB file, multi-segment download, byte-identical SHA-256, `.ldmeta` cleaned up |
| `b_disconnect_then_resume_succeeds` | Server drops the connection after 64 KiB once; crash leaves a valid `.ldmeta` with partial progress; `engine.resume()` completes with identical SHA-256 |
| `c_etag_change_triggers_safe_restart` | Server rotates the ETag per request; resume detects `ServerFileChanged`, logs `RESTARTED` + "server file changed", restarts from scratch correctly |
| `d_batch_txt_and_csv_bounded_at_three` | 25-URL `.txt` and `.csv` batches with `max_concurrent_files = 3`; server-observed peak of distinct concurrently-downloaded files is exactly 3, never more |
| `e_engine_batch_rotating_logger` | 12 downloads with `max_entries = 10` rotate into exactly 2 log files (10 + 2 lines) |
| `f_rejects_traversal_and_ssrf` | `../../malicious.bin` -> `PathTraversalAttempt`; `http://127.0.0.1:9/secret` -> `SsrfBlocked` from a secure-default engine |
| `g_single_stream_fallback_without_ranges` | Server without range support -> single open-ended stream, `segments_used == 1` |
| `h_rate_limit_throttles` | 128 KiB at `per_file_rate_limit_bps = 32 * 1024` takes >= 2 s wall time |

### The test HTTP server (`tests/common/mod.rs`)

Not a mock: a raw `tokio` TCP listener speaking HTTP/1.1 so tests fully
control protocol behavior. Capabilities:

- Per-route `RouteCfg { size, etag, changing_etag, delay_ms, drop_after_bytes,
  drop_times, suppress_range }`.
- `HEAD` responses with `Content-Length`, `Accept-Ranges` (unless suppressed),
  `ETag`; ranged `GET` -> `206 Partial Content` with `Content-Range`,
  including open-ended `bytes=a-` and `If-Range` validation against the
  route's ETag.
- `changing_etag` makes every request observe a fresh ETag (server-side file
  change simulation); `drop_after_bytes` + `drop_times` abruptly terminate the
  N first connections mid-body (truncated responses, no graceful shutdown) to
  exercise the crash/resume path; `suppress_range` ignores `Range` entirely
  and serves full 200 bodies.
- Deterministic bodies: byte at offset `i` is a pure function of
  `seed_for(path)` and `i` (`gen_byte`/`gen_range`), so tests can assert
  exact SHA-256 digests without storing payloads.
- In-flight tracking: `max_get_inflight()` (request level) and
  `max_files_inflight()` (distinct files currently open — the metric the
  batch-concurrency assertion uses).

## CLI e2e (`crates/lombokdownload-cli/tests/cli_test.rs`)

Spawns the real binary via `CARGO_BIN_EXE_lombokdownload`:

- `cli_get_then_verify` — `get` against a range-less server, then `verify`
  accepts the true digest and rejects a wrong one.
- `cli_batch_txt_with_log_rotation` — `.txt` batch with `--concurrent-files 2
  --segments 1 --log-dir --log-max-entries 4`; asserts the 6-file summary
  line, correct output sizes, and exactly 2 rotated log files (4 + 2 lines).
- `cli_batch_csv` — `.csv` batch honoring `filename` and `connections`
  columns (`custom-a.bin`, url-basename fallback `1`, `custom-c.bin`).
- `cli_resume_after_interrupted_download` — a hand-written `.ldmeta`
  (1 MiB, 4 segments, segment 0 half done) is resumed by the `resume`
  subcommand; the meta file is deleted on success.

## NMH tests (`crates/lombokdownload-nmh/tests/nmh_test.rs`)

Eight tests covering framing, dispatch, e2e and packaging:

- `framing_roundtrip_preserves_payloads` — 4-byte native-endian roundtrip of
  several payloads through one stream, clean EOF at the end.
- `framing_rejects_oversized_messages` — a prefix announcing
  `MAX_MESSAGE_BYTES + 1` is rejected before any body read.
- `dispatch_ping_and_status` — `ping` identity/version, `get_status` empty
  queue, unknown method `-32601`, unknown task `-32603`.
- `dispatch_update_concurrency` — `max = 6` applies; `max = 99` errors
  `-32602`.
- `dispatch_enqueue_batch_reaches_core_engine` — `enqueue_batch { path }`
  against the test HTTP server: `queued: 3`, `from_file: true`, tasks poll to
  `completed` with correct file sizes.
- `spawned_binary_speaks_framed_json` — full process e2e: spawn
  `lombokdownload-nmh run --output-dir --allow-private-network`, framed
  `ping`, framed `enqueue_single`, poll `get_status` until completed, clean
  EOF exits 0.
- `install_writes_host_manifests` — 4 manifests (Chrome/Chromium/Edge +
  Firefox) with correct `allowed_origins` / `allowed_extensions`.
- `extension_manifests_are_valid_json` — Chromium `manifest_version = 3`
  (service worker) and Firefox `manifest_version = 2` (gecko id) validated.

## i18n completeness gate

`crates/lombokdownload-core/tests/i18n_completeness.rs` — 5 tests, described
in [I18N_GUIDE.md](I18N_GUIDE.md): message-ID and `$variable` parity for all
12 `.ftl` files, runtime resolution of every message, `_locales`
key/placeholder parity, RTL metadata, language-independent error Display.
CI runs it twice (as part of `cargo test --workspace` and as an explicit
step).

## Cross-platform caveats

The Linux sandbox where development happened could execute everything except
platform-specific runtime paths; those are compile-verified here and proven
by the 3-OS CI matrix (see TD-003 in [TECH_DEBT.md](TECH_DEBT.md)):

- Windows: NMH `reg add` registry install, rename-before-replace semantics
  for `.ldmeta`, and the no-double-handle log rotation.
- macOS: `Library/Application Support` NMH manifest paths and dylib naming.
- The batch-parallelism assertion `peak == 3` is timing-sensitive on very
  slow runners (TD-008); the hard bound `peak <= 3` is deterministic.

## Running everything locally

```sh
cargo fmt --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace                # unit + integration + CLI + NMH + i18n gate
cargo test -p lombokdownload-core --test integration_test
cargo test -p lombokdownload-core --test i18n_completeness
cargo test -p lombokdownload-cli
cargo test -p lombokdownload-nmh
cargo deny check                      # licenses + advisories (needs cargo-deny)
cargo build -p lombokdownload-py --features extension-module   # PyO3 module
cargo build -p lombokdownload-node                             # napi module
gcc crates/lombokdownload-ffi/examples/example.c \
    -I crates/lombokdownload-ffi/include \
    -L target/debug -llombokdownload_ffi -lpthread -ldl -lm -o /tmp/ld_example
node --check extensions/chromium/background.js                 # JS syntax gates
node --check extensions/shared/nmh-client.js
```

CI ([.github/workflows/ci.yml](../.github/workflows/ci.yml)) runs this exact
sequence on Ubuntu, Windows and macOS, plus a separate `cargo-deny` job.
