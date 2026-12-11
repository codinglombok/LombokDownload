# Protocol Specification

This document specifies the wire and on-disk formats of LombokDownload
exactly as implemented in v0.1.0. Anything not written here is not part of the
contract. Sources of truth: `crates/lombokdownload-core/src/metadata.rs`,
`crates/lombokdownload-core/src/logger.rs`, `crates/lombokdownload-core/src/batch_parser.rs`,
`crates/lombokdownload-nmh/src/lib.rs`, and
`crates/lombokdownload-ffi/src/lib.rs` (header:
`crates/lombokdownload-ffi/include/lombokdownload.h`).

## 1. `.ldmeta` resume state schema

One file per download, named `<output_path>.ldmeta`, next to the output file.
Serialization is serde JSON (pretty-printed, two spaces). Format version is
`META_FORMAT_VERSION = 1`.

### Top-level object

| Field | Type | Meaning |
| --- | --- | --- |
| `version` | number | Always `1` (readers must refuse unknown major versions) |
| `url` | string | Source URL |
| `etag` | string or `null` | `ETag` observed at download start, used as the preferred `If-Range` validator |
| `last_modified` | string or `null` | `Last-Modified` observed at download start, fallback validator |
| `total_size` | number or `null` | Total file size in bytes; `null` when the server did not declare it (open-ended download) |
| `output_path` | string | Absolute path of the output file this state belongs to |
| `sha256` | string or `null` | Optional expected SHA-256 of the completed file |
| `segments` | array | Per-segment state vector, in segment-index order |
| `used_range` | boolean | `true` when the download used HTTP `Range` requests (only ranged state can resume; `false` forces a restart) |
| `created_at` | string | UTC timestamp `YYYY-MM-DDTHH:MM:SSZ` |
| `updated_at` | string | UTC timestamp `YYYY-MM-DDTHH:MM:SSZ`, refreshed by the periodic saver (500 ms) |

### `segments[i]` object (`SegmentState`)

| Field | Type | Meaning |
| --- | --- | --- |
| `index` | number | 0-based segment index, unique within one download |
| `start` | number | First byte of the segment (inclusive), absolute file offset |
| `current` | number | Next byte to fetch; all bytes `< current` are already on disk |
| `end` | number | Last byte of the segment (inclusive). `18446744073709551615` (`u64::MAX`) marks an open-ended segment whose total size the server did not declare |
| `completed` | boolean | `true` when this segment has fully landed on disk |

### Write protocol

- Save = write `<output_path>.ldmeta.tmp` -> `sync_all()` on the tmp file ->
  (Windows only: `remove_file` the existing target) -> `rename` tmp onto
  `<output_path>.ldmeta` -> best-effort `sync_all()` on the parent directory.
  Readers therefore always see the previous or the new complete state; a
  leftover `.ldmeta.tmp` is garbage, never truth.
- Success cleanup: `remove_files()` deletes both `.ldmeta` and `.ldmeta.tmp`
  after the last byte is durable and the optional SHA-256 check passed.
- Resume legality: a state may be used only when its validator (ETag, else
  Last-Modified) matches the fresh probe, its `total_size` matches, the
  on-disk file length equals `total_size`, and `used_range` is `true`.
  Otherwise the state is removed and the download restarts (`RESTARTED` log
  event).

Known protocol limitation (deliberate, see TD-007 in
[TECH_DEBT.md](TECH_DEBT.md)): a server that ignores `If-Range` and answers
`206 Partial Content` regardless cannot be detected by the client; `If-Range`
is the mechanism the spec mandates. A server answering `200 OK` to a ranged
request is detected and handled (restart or single-stream fallback).

## 2. Rotating log line format

Log files are UTF-8 text named `lombokdownload_YYYYMMDD_NNN.txt` (base
`lombokdownload`, UTC date, 3-digit sequence number starting at `_001`),
written into the configured log directory. Each event is exactly one line:

```
[TIMESTAMP_UTC] | STATUS | HTTP_CODE | BYTES | AVG_SPEED | FILENAME | URL | ERROR_MSG
```

Eight pipe-separated fields, in order:

| # | Field | Format | Notes |
| --- | --- | --- | --- |
| 1 | Timestamp | `[YYYY-MM-DDTHH:MM:SSZ]` | UTC, dependency-free civil-from-days formatting (`timefmt.rs`) |
| 2 | Status | word | `SUCCESS`, `FAILED`, `RESUMED`, `RESTARTED`, `RETRY`, `INFO` |
| 3 | HTTP code | digits or `-` | Status of the final response; `-` when not applicable (`http_code == 0`) |
| 4 | Bytes | digits | Bytes transferred for the event |
| 5 | Average speed | human string or `-` | Output of `fmt_speed()`: `512 B/s`, `1.00 KB/s`, `2.50 MB/s`, `1.00 GB/s` (binary KB/MB/GB), `-` when unknown |
| 6 | Filename | string | Sanitized output file name |
| 7 | URL | string | Source URL |
| 8 | Error message | string or `-` | `-` when absent |

To keep the field count stable, `sanitize_field()` replaces any `|` inside
user data with `/` and any `\n`, `\r`, `\t` or NUL with a space — a log line
never contains a newline, and `format_entry()` always yields exactly eight
` | `-separated fields (asserted by the unit test `line_format_has_eight_fields`).

### Rotation rules

- Rotation triggers when **either** threshold is reached:
  `max_entries` (`LogRotationConfig.max_entries`) or `max_bytes`
  (`LogRotationConfig.max_bytes`). Both are optional; `None` disables that
  threshold; `0` is rejected at validation time.
- The entry-count threshold is checked **after** the write, so each file
  contains exactly `max_entries` lines (e.g. 25 entries at 10/file produce
  files with 10, 10 and 5 lines).
- The byte threshold is checked **before** the write, so a file never exceeds
  its budget unless a single line alone is larger than the budget.
- On rotation the logger `flush()`es, calls `sync_all()`, and **explicitly
  drops** the old file handle before opening the next sequence number. Two
  handles are never open at once, which is also what avoids Windows file
  locking (`os error 32`) when the same directory is re-opened.
- Sequence numbers are re-scanned from the directory on every open
  (`next_sequence()`), so a restarted process continues at `_NNN+1` and never
  overwrites previous logs.

### Zero-lost-lines guarantee

Every accepted entry is written exactly once and every write is `flush()`ed;
rotation closes the old handle before the new one is opened, so there is no
in-flight handle that could lose buffered data. The concurrency test
(`concurrent_writers_never_lose_lines`) proves 8 threads x 50 entries produce
exactly 400 lines across rotated files.

## 3. Batch file formats

### `.txt` list (`parse_txt_batch`)

- One absolute URL per line, `http`/`https` only.
- Blank lines and lines whose first non-blank character is `#` are comments
  and are skipped.
- Errors carry the 1-based source line number:
  `DownloadError::BatchParseError { line, message }` (e.g. `notaurl` on line 2
  reports `line: 2`; an `ftp://` scheme on line 1 reports `line: 1`).

Example:

```text
# nightly mirrors
https://mirror.example.org/iso/debian.iso
https://example.com/backup-2026.tar.zst
```

### `.csv` list (`parse_csv_batch`)

- RFC 4180: quoted fields, doubled-quote escaping, `flexible = false` (every
  record must match the header width).
- Header must contain a `url` column; `filename`, `subdir`, `sha256` and
  `connections` are optional and may appear in any order (matched
  case-insensitively after trimming).

Canonical header:

```csv
url,filename,subdir,sha256,connections
```

| Column | Required | Validation |
| --- | --- | --- |
| `url` | yes | Parses as absolute `http`/`https` URL; empty value errors |
| `filename` | no | Sanitized later by `sanitize_filename()` |
| `subdir` | no | Multi-component relative subdirectory inside the output dir |
| `sha256` | no | Exactly 64 hex characters (case-insensitive) |
| `connections` | no | Integer in `1..=32` (`SEGMENTS_PER_FILE_LIMIT`), overrides the engine default for that file |

- Data lines are counted from 2 (the header is line 1): the first data line
  is line 2, the second line 3, and so on; every parse error reports that
  number. A missing `url` column or a malformed header is reported at line 1.

Example:

```csv
url,filename,subdir,sha256,connections
"https://a.example.com/x.zip","a, with comma.zip","docs",,
https://b.example.com/y.bin,,,"e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855",4
```

## 4. Native Messaging Host protocol

The host binary is `lombokdownload-nmh`; its registered host name is
`codinglombok.lombokdownload` (`HOST_NAME`).

### Framing

- Direction-independent: both stdin (requests) and stdout (responses) use the
  Chrome native-messaging framing — a 32-bit unsigned integer length prefix
  in **native endianness** (`u32::from_ne_bytes`), immediately followed by
  that many bytes of UTF-8 JSON.
- Hard cap: `MAX_MESSAGE_BYTES = 1_048_576` (1 MiB) per frame, in both
  directions. A larger announced length is rejected (`FramingError::Oversized`)
  **before** the body is read, so a hostile peer cannot make the host
  allocate gigabytes.
- A clean EOF with no partial prefix ends the run loop (`read_message`
  returns `None`); a truncated prefix is an IO error.
- Non-JSON payloads produce a synthetic response
  `{"requestId": 0, "error": {"code": -32700, "message": "malformed JSON request: ..."}}`.

### Request and response envelopes

Request:

```json
{"requestId": <u64>, "method": "<name>", "params": { ... }}
```

Response (success):

```json
{"requestId": <same>, "result": { ... }}
```

Response (error):

```json
{"requestId": <same>, "error": {"code": <i64>, "message": "<text>"}}
```

Error codes: `-32601` unknown method, `-32602` invalid/missing params,
`-32603` internal error (engine call failed), `-32700` malformed JSON.

### Methods

| Method | `params` | `result` | Notes |
| --- | --- | --- | --- |
| `ping` | (none) | `{"pong": true, "name": "codinglombok.lombokdownload", "version": "0.1.0"}` | Liveness + version probe used by the popup status dot |
| `enqueue_single` | `url` (required string), `filename`, `subdir`, `sha256` (optional strings), `connections` (optional number) | `{"queued": 1, "from_file": false, "note": "poll get_status ..."}` | One URL queued through `download_batch`; the download is spawned on the host runtime and returns immediately |
| `enqueue_batch` | `urls` (array of strings) **or** `path` (path to a `.txt`/`.csv` batch file) | `{"queued": <count>, "from_file": <bool>, "note": "..."}` | `from_file` is `true` when the entries came from a parsed file; parse errors surface as `-32602` |
| `get_status` | (none) | `{"tasks": [TaskInfo...], "output_dir": "<path>"}` | `TaskInfo` objects: `id`, `url`, `status` (`queued`/`running`/`paused`/`completed`/`failed`), `bytes_done`, `total_bytes`, `output_path`, `error` |
| `pause_task` | `id` (required number) | `{"id": <id>, "paused": true}` | Unknown ids error with `-32603` |
| `resume_task` | `id` (required number) | `{"id": <id>, "paused": false}` | Unknown ids error with `-32603` |
| `update_concurrency` | `max` (required number) | `{"max_concurrent_files": <max>}` | Validated `1..=16`; out-of-range values error with `-32602` |

See TD-011 in [TECH_DEBT.md](TECH_DEBT.md) for the enqueue visibility caveat
(an immediate `get_status` may briefly show an empty queue; ids become visible
within one polling interval).

### Host installation manifests

`lombokdownload-nmh install --chrome-id <ID> --firefox-id <ID>` (at least one
required) writes `codinglombok.lombokdownload.json` manifests:

- Chrome/Chromium/Edge form: `{"name": ..., "path": <host exe>, "type":
  "stdio", "allowed_origins": ["chrome-extension://<ID>/"]}` into
  `~/.config/google-chrome/NativeMessagingHosts`,
  `~/.config/chromium/NativeMessagingHosts`,
  `~/.config/microsoft-edge/NativeMessagingHosts` (Linux) or
  `~/Library/Application Support/Google/Chrome/NativeMessagingHosts` (macOS).
- Firefox form: identical shape with `"allowed_extensions": ["<ID>"]` into
  `~/.mozilla/native-messaging-hosts` (Linux) or
  `~/Library/Application Support/Mozilla/NativeMessagingHosts` (macOS).
- Windows: manifests under
  `%USERPROFILE%\AppData\Local\lombokdownload\NativeMessagingHosts`, plus
  `HKCU\Software\Google\Chrome\NativeMessagingHosts\codinglombok.lombokdownload`
  and `HKCU\Software\Mozilla\NativeMessagingHosts\...` registry values
  pointing at the manifest (written via `reg add`).

## 5. C-ABI reference

Header: `crates/lombokdownload-ffi/include/lombokdownload.h`, generated by
cbindgen at build time (`build.rs`, config in `cbindgen.toml`), include guard
`LOMBOKDOWNLOAD_H`. All strings are NUL-terminated UTF-8.

### `LdStatus` codes

| Constant | Value | Meaning |
| --- | --- | --- |
| `LD_OK` | 0 | Success |
| `LD_ERR_INVALID_ARG` | 1 | A required argument was null or out of range |
| `LD_ERR_ENGINE` | 2 | The engine reported an error (see `ld_last_error`) |
| `LD_ERR_PANIC` | 3 | A Rust panic was caught at the FFI boundary |
| `LD_ERR_PARSE` | 4 | A batch file could not be parsed |
| `LD_ERR_IO` | 5 | Local filesystem failure |

### Functions

| Signature | Frees / lifetime | Behavior |
| --- | --- | --- |
| `struct LdEngine *ld_engine_new(uint32_t max_concurrent_files, uint32_t segments_per_file, uint64_t global_rate_limit_bps, uint64_t per_file_rate_limit_bps, int allow_private_network, const char *log_dir, uint32_t log_max_entries, uint64_t log_max_bytes)` | Call `ld_engine_free` on the returned handle | Creates an engine with its own tokio runtime; numeric params are clamped (`max_concurrent_files` to `1..=16`, `segments_per_file` to `1..=32`, rate `0` = unlimited); `log_dir != NULL` plus a non-zero threshold attaches a rotating logger; returns `NULL` on failure (details in `ld_last_error`) |
| `int ld_download_single(struct LdEngine *engine, const char *url, const char *output_dir, uint32_t connections, const char *sha256)` | — | Blocking single download; `connections > 0` overrides segments; `sha256` may be `NULL`; on success `ld_last_error` reports bytes and path |
| `int ld_engine_enqueue_batch_file(struct LdEngine *engine, const char *batch_path, const char *output_dir)` | — | Parses `.txt`/`.csv` (by extension) and stores the entries on the handle; parse failure returns `LD_ERR_PARSE` |
| `int ld_engine_start(struct LdEngine *engine)` | — | Runs the stored batch to completion; returns `LD_OK` only when every entry succeeded; the stored batch is consumed by the call |
| `void ld_engine_free(struct LdEngine *engine)` | Frees the handle; handle invalid afterwards | `NULL` is accepted as a no-op |
| `const char *ld_last_error(void)` | Do **not** free; valid until the next `ld_*` call on the same thread | Thread-local last-error message (UTF-8, NUL-terminated); empty string when no error was recorded |
| `void ld_string_free(char *s)` | Frees a string previously returned by this library | Wraps `CString::from_raw` |

### Boundary guarantees

- Every exported function is wrapped in `std::panic::catch_unwind`; a panic
  inside Rust returns `LD_ERR_PANIC` (or a `NULL` engine from
  `ld_engine_new`) instead of unwinding across the boundary.
- Status-to-error mapping: `InvalidUrl`/`InvalidConfig` ->
  `LD_ERR_INVALID_ARG`, `BatchParseError` -> `LD_ERR_PARSE`, `Io` ->
  `LD_ERR_IO`, everything else -> `LD_ERR_ENGINE`.
- Memory rules (who frees what) and language-port examples: see
  [FFI_PORTING_GUIDE.md](FFI_PORTING_GUIDE.md).
