# ADR-003: Rolling TXT Log Rotation with Explicit Handle Drop

- **Status:** Accepted
- **Date:** 2026-12-11 (Stage 1, commit `da995bf`)

## Context

Every download event must be recorded in a format an operator can grep:
LombokDownload writes one line per event in the fixed eight-field pipe format
`[TIMESTAMP_UTC] | STATUS | HTTP_CODE | BYTES | AVG_SPEED | FILENAME | URL |
ERROR_MSG` into `lombokdownload_YYYYMMDD_NNN.txt`. Constraints discovered
during Stage 1:

- Long batch runs must not grow one log file without bound: rotation
  thresholds are needed on both entry count (`max_entries`) and byte size
  (`max_bytes`), each independently optional.
- Multiple segment workers log concurrently; lines must never interleave or
  disappear.
- On Windows, opening a file that another handle in the same process still
  holds locked fails with **os error 32** (`ERROR_SHARING_VIOLATION`) —
  a rotating logger that opens the next file before fully closing the old one
  breaks specifically on the platform this project supports.
- Restarting the CLI/NMH must not overwrite previous logs.
- `RotationError` paths must not panic the engine.

## Decision

1. **One writer, one handle, one mutex.** All writes go through
   `RotatingLogger`'s `Mutex<LoggerInner>`; `LoggerInner` holds the single
   `Option<File>`. There is never more than one open log handle per logger
   instance.
2. **Rotation sequence = flush -> sync_all -> drop -> open.**
   `rotate_locked()` takes the handle out of the slot, `flush()`es, calls
   `sync_all()`, and then lets it **drop** — the old file is fully closed
   before `open_next()` creates `lombokdownload_YYYYMMDD_NNN.txt` with the
   next sequence number. `close()` follows the identical sequence and is
   idempotent. This ordering is the load-bearing detail that avoids Windows
   `os error 32` and guarantees no buffered line can be lost at the boundary.
3. **Threshold semantics are split on purpose:**
   - the byte threshold is checked **before** writing (pre-check), so a file
     never exceeds its budget unless a single line alone exceeds it;
   - the entry-count threshold is checked **after** writing, so files contain
     exactly `max_entries` lines (25 entries at 10 produce 10/10/5).
4. **No lost lines:** each accepted entry is written and `flush()`ed inside
   the same lock; rotation cannot interleave with a partial write. Fields are
   sanitized by `sanitize_field()` (`|` -> `/`, control characters -> space)
   so an event is always exactly one line with exactly eight fields.
5. **Restart safety via directory scan:** `next_sequence()` scans
   `{base}_*_{NNN}.txt` and continues at `max + 1`, so a restarted process
   appends `_002` instead of overwriting `_001`.
6. **Sequence and date in the name** (`{base}_{YYYYMMDD}_{NNN}.txt`): UTC
   date from the dependency-free `timefmt::now_utc_date()`, zero-padded
  3-digit sequence; the name format is part of the contract
  ([PROTOCOL_SPEC.md](../PROTOCOL_SPEC.md) section 2).

## Consequences

- Positive: zero lost lines under concurrency — proven by
  `concurrent_writers_never_lose_lines` (8 threads x 50 entries = exactly 400
  lines) — and exact rotation sizes proven by
  `entry_count_rotation_produces_exact_file_sizes` (10/10/5) and
  `byte_size_rotation_never_exceeds_budget`.
- Positive: no fd leak — the single-handle invariant makes every rotation
  close-before-open; safe on Windows by construction.
- Positive: a plain `.txt` file is greppable with any tool; the engine needs
  no calendar dependency for the timestamp (Hinnant civil-from-days in
  `timefmt.rs`).
- Negative: rotation cost includes `sync_all()`; acceptable because rotation
  is rare (hundreds or thousands of lines per file).
- Negative: text logs are not structured queries — accepted; the structured
  data path is `task_snapshot()` / `.ldmeta`, the log is the human audit
  trail.
- Negative: sequence discovery scans the directory on every open; log
  directories are expected to hold a bounded number of rotated files, and the
  scan is O(directory size), negligible at that scale.

## Alternatives considered

- **tracing/`log` crates with a rotation appender plugin** — rejected: the
  required guarantees (exact entry counts per file, byte-budget pre-check,
  drop-before-open ordering, eight-field line contract) would live in a third
  party's appender; the engine would still need its own wrapper, doubling the
  failure surface. The whole logger is ~230 lines including tests.
- **JSON Lines log** — rejected: less pleasant to read in a terminal, and the
  pipe format with sanitized fields was a hard requirement of the project
  spec.
- **One file per run (`PID` in the name)** — rejected: unbounded file count
  for long-running NMH hosts; byte/entry thresholds exist precisely to bound
  disk usage.
- **Open-next-then-close-old** (rotate first, swap handles) — rejected: on
  Windows this hits `ERROR_SHARING_VIOLATION` when the same base name is
  reopened, and on any OS it holds two handles across the switch; the
  close-before-open order is the whole point of this ADR.
- **memmap or buffered-no-flush writer** — rejected: `flush()` per line is
  what makes the zero-lost-lines guarantee meaningful for a crash-prone
  workload (the logger exists to record crashes).
