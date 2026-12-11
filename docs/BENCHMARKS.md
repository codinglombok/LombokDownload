# Benchmarks

Methodology only. **Every result table in this document is
`UNVERIFIED / PENDING_RUN`**: no performance number in this repository is real
until `cargo bench` / `hyperfine` actually produced it. This honors the
honesty contract in [MASTERPLAN.md](MASTERPLAN.md) — benchmark claims without
a recorded run are forbidden. When the first real runs exist, this file gets
filled in and linked from [PROGRESS.md](PROGRESS.md); until then every table
stays marked `UNVERIFIED / PENDING_RUN`.

## Why numbers are missing

The development sandbox (Linux) has noisy shared CPUs and no pinned
frequency/governance control. Publishing numbers measured there would be
dishonest and unreproducible. The benchmarks below are defined, prepared and
reviewable; the numbers land with the first measurement campaign (planned for
v0.2.0, see [MASTERPLAN.md](MASTERPLAN.md)).

## Micro-benchmarks (criterion)

Planned benches in a new `crates/lombokdownload-core/benches/` target
(criterion, feature-gated so the default build is unaffected):

| Bench | Function under test | Why it matters |
| --- | --- | --- |
| `bench_plan_segments` | `segmenter::plan_segments(total, k)` | Runs on every fresh download; must stay O(k) with cheap allocation |
| `bench_logger_rotation` | `RotatingLogger::log` across a `max_entries` boundary | Rotation cost (flush + sync + reopen) must not spike per-entry latency |
| `bench_sha256_hashing` | the 64 KiB-buffered SHA-256 loop used by `sha256_file()` | Throughput bound of checksum verification |

Method rules for the runs:

- Release profile of the workspace (`lto = "thin"`, `codegen-units = 1`)
  applies; benches run on the same machine, same commit, no parallel load.
- Criterion defaults (3 s warm-up/measure) with at least 100 samples;
  report mean, median, std-dev and the regression slope, not a single number.
- Each table row records the exact command, date, commit hash and CPU.

### Result table (criterion)

| Bench | mean | median | std-dev | slope vs baseline |
| --- | --- | --- | --- | --- |
| `plan_segments/1MiB/4` | UNVERIFIED / PENDING_RUN | UNVERIFIED / PENDING_RUN | UNVERIFIED / PENDING_RUN | UNVERIFIED / PENDING_RUN |
| `logger/rotate@1000_entries` | UNVERIFIED / PENDING_RUN | UNVERIFIED / PENDING_RUN | UNVERIFIED / PENDING_RUN | UNVERIFIED / PENDING_RUN |
| `sha256/64KiB_chunks` | UNVERIFIED / PENDING_RUN | UNVERIFIED / PENDING_RUN | UNVERIFIED / PENDING_RUN | UNVERIFIED / PENDING_RUN |

## Macro-benchmarks (hyperfine)

Real binaries, real HTTP traffic, wall-clock medians. The local test server
from the integration suite is used so numbers are reproducible against a
known peer; separate runs against a live remote host are labeled as such.

Scenarios:

1. **CLI `get` vs `curl` single connection** — same file, same server:
   `lombokdownload get <url> -o <dir> --connections 1` versus
   `curl -sS -o /dev/null <url>`. Measures single-stream overhead of the
   engine (probe + metadata writes) against a plain transfer.
2. **CLI `get` with 1 / 4 / 16 connections** — `--connections 1|4|16`
   against the same file; demonstrates multi-segment acceleration on a
   server whose per-connection throughput is limited (a throttled test
   server route).
3. **Batch of 25 with 1 / 4 / 16 concurrent files** — `batch batch.txt -o
   <dir> --concurrent-files 1|4|16 --queue-delay-ms 0` equivalent via a
   `.txt` list of 25 URLs against the test server.

Example command lines (to be executed verbatim and recorded):

```sh
# single-connection baseline comparison
hyperfine --warmup 3 \
  "target/release/lombokdownload get http://127.0.0.1:8080/big -o /tmp/bench-out --connections 1 --allow-private-network" \
  "curl -sS -o /dev/null http://127.0.0.1:8080/big"

# segment scaling
hyperfine --warmup 2 --export-json results-segments.json \
  "target/release/lombokdownload get http://127.0.0.1:8080/big -o /tmp/bench-out --connections 1 --allow-private-network" \
  "target/release/lombokdownload get http://127.0.0.1:8080/big -o /tmp/bench-out --connections 4 --allow-private-network" \
  "target/release/lombokdownload get http://127.0.0.1:8080/big -o /tmp/bench-out --connections 16 --allow-private-network"
```

### Result table (hyperfine)

| Scenario | mean wall time | min | max | relative |
| --- | --- | --- | --- | --- |
| `get` 1 connection | UNVERIFIED / PENDING_RUN | UNVERIFIED / PENDING_RUN | UNVERIFIED / PENDING_RUN | UNVERIFIED / PENDING_RUN |
| `get` 4 connections | UNVERIFIED / PENDING_RUN | UNVERIFIED / PENDING_RUN | UNVERIFIED / PENDING_RUN | UNVERIFIED / PENDING_RUN |
| `get` 16 connections | UNVERIFIED / PENDING_RUN | UNVERIFIED / PENDING_RUN | UNVERIFIED / PENDING_RUN | UNVERIFIED / PENDING_RUN |
| batch of 25, 1 concurrent file | UNVERIFIED / PENDING_RUN | UNVERIFIED / PENDING_RUN | UNVERIFIED / PENDING_RUN | UNVERIFIED / PENDING_RUN |
| batch of 25, 4 concurrent files | UNVERIFIED / PENDING_RUN | UNVERIFIED / PENDING_RUN | UNVERIFIED / PENDING_RUN | UNVERIFIED / PENDING_RUN |
| batch of 25, 16 concurrent files | UNVERIFIED / PENDING_RUN | UNVERIFIED / PENDING_RUN | UNVERIFIED / PENDING_RUN | UNVERIFIED / PENDING_RUN |
| `curl` single-connection baseline | UNVERIFIED / PENDING_RUN | UNVERIFIED / PENDING_RUN | UNVERIFIED / PENDING_RUN | UNVERIFIED / PENDING_RUN |

## Environment spec template

Fill one block per measurement campaign; a number without this block is not
accepted into the repository:

```text
date:          (UTC date of the run)
commit:        (full 40-char git commit hash)
machine:       (model, virtualization: bare-metal / VM / container)
cpu:           (model, cores, frequency governor, turbo on/off)
memory:        (size, speed)
os:            (distribution, kernel version)
rust:          (rustc --version, toolchain from rust-toolchain.toml)
hyperfine:     (version) / criterion: (version)
server:        (test server configuration: route sizes, throttle, delays)
notes:         (anything unusual: network load, thermal state)
```

## What we will NOT claim

- Throughput numbers measured against arbitrary live websites (unreproducible).
- "Nx faster than curl" claims without the full environment block and raw
  hyperfine JSON attached.
- Any number that predates the toolchain commit it supposedly measured.
