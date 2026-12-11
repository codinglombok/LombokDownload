# ADR-002: Atomic Resume Metadata via Write-Then-Rename

- **Status:** Accepted
- **Date:** 2026-12-11 (Stage 1, commit `da995bf`)

## Context

Downloads must survive crashes: a `kill -9`, power loss, or OOM can interrupt
a multi-segment transfer at any instant, and the byte-exact resume feature
needs a state file (`<output>.ldmeta`) that records URL, ETag /
Last-Modified, total size and per-segment cursors (`SegmentState { index,
start, current, end, completed }`, with `end = u64::MAX` for open-ended
single streams). The state is rewritten frequently — a periodic saver ticks
every 500 ms and every worker updates cursors continuously — so the writer
runs concurrently with readers (a later resume) and with abrupt process
death. A naive in-place rewrite would, with realistic probability, leave a
half-written JSON file exactly in the crash scenarios the feature exists for.
Windows adds a second constraint: its `rename()` fails when the destination
exists.

## Decision

1. **Atomic write-then-rename** in `DownloadMetadata::save()`
   (`crates/lombokdownload-core/src/metadata.rs`):
   - serialize the full state to `<output>.ldmeta.tmp`
     (`DownloadMetadata::tmp_path_for()`),
   - write it and call `sync_all()` on the tmp file while its handle is open,
   - drop the tmp handle (closed before the rename),
   - on Windows only: `remove_file` the existing `.ldmeta` first (rename
     onto an existing destination fails there; on Unix the rename is atomic
     either way),
   - `rename` the tmp file onto `<output>.ldmeta`,
   - best-effort `sync_all()` on the parent directory so the rename entry
     itself is durable.
2. **Never trust a damaged state:** `load()` surfaces corrupt JSON as
   `DownloadError::Json`; the engine reacts by `remove_files()` (both
   `.ldmeta` and the leftover `.ldmeta.tmp`) and restarting the download
   fresh — a partial resume from untrusted data is impossible by design.
3. **Legal resume is validated, not assumed:** before resuming, the engine
   re-probes the server; mismatched ETag / Last-Modified or total size yields
   `ServerFileChanged`, a missing/short on-disk file or `used_range = false`
   yields a safe restart, and every resumed segment carries `If-Range`.
4. **Cleanup is ordered:** the `.ldmeta` files are deleted only after the
   output is truncated to the exact size, `sync_all()`ed, and the optional
   SHA-256 verified (`finish_download`), so the crash window between "last
   byte" and "state deletion" resolves to "resume finds `is_complete()` and
   finishes cleanly".

## Consequences

- Positive: at every instant a reader sees either the previous complete
  state or the new complete state; no journaling, no schema migration logic,
  no lock file.
- Positive: the state file itself is a documented artifact
  ([PROTOCOL_SPEC.md](../PROTOCOL_SPEC.md) section 1, `version = 1`) that
  third-party tools can inspect.
- Negative: two file operations per save (write tmp, rename) instead of one;
  at a 500 ms tick this is negligible against network throughput.
- Negative: on Windows there is a moment between `remove_file` and `rename`
  where no `.ldmeta` exists; a crash exactly there loses resumability for
  that file (it restarts from scratch — safe, merely slower). Avoiding that
  window on Windows would require `ReplaceFile`/`MoveFileEx` tricks with
  their own edge cases; accepted as documented behavior.
- Positive: the leftover `.ldmeta.tmp` after a crash is inert garbage that
  the next successful save reuses and `remove_files()` cleans; `.gitignore`
  excludes both patterns.
- Proven by: `atomic_save_then_load_roundtrip` and
  `save_overwrites_existing_state_atomically` (unit), plus integration test
  (b) `b_disconnect_then_resume_succeeds` end-to-end against a server that
  abruptly drops the connection.

## Alternatives considered

- **In-place rewrite with fsync** — rejected: a crash mid-write corrupts the
  state; corruption detection (checksums inside the file) would add schema
  complexity without removing the risk, only the silent version of it.
- **Append-only journal (WAL)** — rejected: needs compaction, replay logic
  and ordering rules; far more code for the same guarantee the rename gives
  for free.
- **SQLite state store** — rejected: adds a compiled dependency and a
  non-inspectable binary format for a handful of fields; the JSON file is
  user-readable and diffable.
- **No persistence; re-HEAD and restart on crash** — rejected: wastes all
  transferred bytes; the 500 ms saver plus resume is the entire point of the
  feature.
- **Write state only at pause/finish** — rejected: an unexpected crash
  between ticks would lose up to the whole transfer; the periodic saver is
  cheap and keeps the loss window bounded.
