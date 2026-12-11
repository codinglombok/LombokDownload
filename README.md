# LombokDownload

[![CI](https://img.shields.io/github/actions/workflow/status/codinglombok/LombokDownload/ci.yml?branch=main&label=CI)](https://github.com/codinglombok/LombokDownload/actions/workflows/ci.yml)
[![License: MIT OR Apache-2.0](https://img.shields.io/badge/license-MIT%20OR%20Apache--2.0-blue.svg)](#license)

**LombokDownload** is a multi-segment HTTP/HTTPS download accelerator written in
Rust. It splits a single file into parallel byte-range segments, steals work
dynamically from finished segments, survives crashes with an atomic
write-then-rename resume file, paces large batches through a bounded queue with
exponential backoff, writes a rolling `.txt` activity log that never loses a
line, and treats SSRF and path traversal as first-class threats. The same core
engine is exposed as a command-line tool, a Native Messaging Host for browser
extensions, and bindings for C/C++, Python, Node.js, Go, C#, Dart and Swift.

- Version: `0.1.0`
- License: dual `MIT OR Apache-2.0`
- Repository: <https://github.com/codinglombok/LombokDownload>
- Toolchain: Rust stable (edition 2021, `clippy` + `rustfmt` pinned in `rust-toolchain.toml`)

## Features

- **Multi-segment downloads** — up to `segments_per_file` (default `4`, safe
  range `1..=32`) parallel `Range` requests per file, planned by
  `plan_segments()` after a `HEAD` / 1-byte ranged `GET` probe.
- **Dynamic work-stealing** — a finished segment worker splits the most
  remaining segment in half (`MIN_STEAL_BYTES = 256 KiB` minimum) instead of
  idling; straddled chunks are truncated at the boundary automatically.
- **Crash-safe resume** — per-file `.ldmeta` state (ETag, Last-Modified, total
  size, per-segment cursors) saved with the atomic
  write-then-rename pattern every 500 ms; resume validates the server file
  through `If-Range` and restarts safely when it changed.
- **Bounded batch queue** — `max_concurrent_files` (default `3`, safe range
  `1..=16`) enforced by a `tokio::sync::Semaphore`, with jittered queue pacing
  and exponential backoff (honoring `Retry-After`) on HTTP 429/503.
- **Token-bucket rate limiting** — independent global and per-file byte-per-second
  limiters with one-second burst capacity.
- **Rotating activity log** — UTF-8 `.txt` lines in the fixed format
  `[TIMESTAMP_UTC] | STATUS | HTTP_CODE | BYTES | AVG_SPEED | FILENAME | URL | ERROR_MSG`,
  rotating on entry count and/or byte budget with zero lost lines and no
  double-open file handles (no Windows `os error 32`).
- **Security by design** — strict `rustls` TLS only, scheme allow-list, private
  IP-literal and DNS-resolved SSRF rejection (redirects included), filename
  sanitization with Windows reserved-device-name protection, and a
  canonical-prefix path-traversal guard.
- **Batch lists** — `.txt` (one URL per line, `#` comments) and RFC 4180 `.csv`
  with precise 1-based line numbers on every parse error.
- **Optional SHA-256 verification** of every finished download.
- **12-language i18n** (Project Fluent for the core/CLI, WebExtension
  `_locales` for the popup) with a completeness gate in CI.
- **Desktop GUI** (`lombokdownload-gui`) — an IDM/FDM-style window over the
  same engine: download queue with live per-file progress and speed,
  pause/resume/retry, output-folder settings, and a 12-language UI (see
  [Desktop GUI](#desktop-gui)).

## Architecture

```mermaid
flowchart TB
    subgraph frontends["Frontends"]
        CLI["lombokdownload-cli<br/>(get / batch / resume / verify)"]
        NMH["lombokdownload-nmh<br/>(Native Messaging Host)"]
        PY["lombokdownload-py<br/>(PyO3, maturin)"]
        NODE["lombokdownload-node<br/>(napi-rs)"]
        FFI["lombokdownload-ffi<br/>(C-ABI + cbindgen header)"]
        EXT["Browser extensions<br/>(Chromium MV3 / Firefox MV2)"]
    end
    subgraph core["lombokdownload-core"]
        ENGINE["DownloadEngine<br/>segment workers + work-stealing"]
        QUEUE["Bounded batch queue<br/>Semaphore + backoff"]
        META["DownloadMetadata<br/>.ldmeta atomic resume state"]
        LOG["RotatingLogger<br/>rolling .txt activity log"]
        SEC["security<br/>SSRF + path traversal guards"]
        SEG["segmenter<br/>probe / plan / TokenBucket"]
        I18N["i18n (Fluent, 12 languages)"]
    end
    CLI --> ENGINE
    PY --> ENGINE
    NODE --> ENGINE
    FFI --> ENGINE
    NMH --> ENGINE
    EXT -- "framed JSON over stdio<br/>(32-bit native-endian length, 1 MiB cap)" --> NMH
    ENGINE --> SEG
    ENGINE --> META
    ENGINE --> LOG
    ENGINE --> SEC
    ENGINE --> QUEUE
    ENGINE -- "HTTP/HTTPS via reqwest (rustls)" --> WEB[("HTTP servers")]
```

## Install from source

Rust stable is required (`rustup` installs the toolchain pinned in
`rust-toolchain.toml`, including `clippy` and `rustfmt`).

```sh
git clone https://github.com/codinglombok/LombokDownload.git
cd LombokDownload
cargo build --release -p lombokdownload-cli -p lombokdownload-nmh
```

The binaries land in `target/release/`:

- `lombokdownload` — the CLI
- `lombokdownload-nmh` — the Native Messaging Host
- `lombokdownload-gui` — the desktop app

To build everything (including the FFI shared library and the Python / Node.js
native modules):

```sh
cargo build --workspace
```

Run the test suite (unit, integration, CLI, NMH and the i18n completeness gate):

```sh
cargo test --workspace
```

## Desktop GUI

`lombokdownload-gui` is the windowed front end (IDM/FDM style) built directly
on `lombokdownload-core` — same engine, same security defaults, zero duplicated
logic. Design rationale: [ADR-004](docs/ADR/004-desktop-gui-egui.md).

```sh
cargo run --release -p lombokdownload-gui
```

What you get in one window:

- **Toolbar** — paste an `http(s)` URL, press Enter (or *Add download*);
  *Open folder* and *Clear finished* shortcuts.
- **Settings panel** — output folder (with Downloads/Desktop/Home quick
  picks), segments per file (1–32), max concurrent files (1–16, applied live),
  optional global rate limit (`5MB` syntax), private-network allowance for
  LANs, and a language selector.
- **Queue** — one row per download: colored status chip (queued/running/
  paused/completed/failed), truncated URL, live progress bar with transferred/
  total bytes and measured speed, plus per-row Pause / Resume / Retry.
- **Status bar** — aggregate active/done/failed counts and total speed, plus
  recent event notices.
- **12 languages** — same locale set as the engine (`en`, `id`, `zh-Hans`,
  `es`, `ar`, `hi`, `fr`, `de`, `ja`, `ko`, `pt`, `ru`), switched live,
  persisted with the rest of the settings in
  `<config>/lombokdownload/settings.json`.

Installers are built by the release workflow for every tag:

| Platform | Artifact | Install |
| --- | --- | --- |
| Windows x64 | `LombokDownload-setup-<ver>.exe` | Inno Setup wizard (GUI + CLI + NMH) |
| Debian/Ubuntu amd64 | `lombokdownload-gui_<ver>_amd64.deb` | `sudo apt install ./…deb` |
| All 6 release targets | portable archive | extract & run `lombokdownload-gui` |

## CLI usage

All flags below are taken directly from `crates/lombokdownload-cli/src/main.rs`.

### Download a single file

```sh
lombokdownload get https://example.com/big.iso -o ./downloads \
  --connections 8 \
  --rate-limit 5MB \
  --filename big.iso \
  --sha256 <64-hex-digest>
```

| Flag | Meaning |
| --- | --- |
| `-o, --output <DIR>` | Output directory (created on demand) |
| `--connections <N>` | Parallel byte segments for this file (1..=32) |
| `--rate-limit <RATE>` | Global limit, e.g. `5MB`, `512KiB`, or plain bytes per second |
| `--filename <NAME>` | Explicit file name override (sanitized) |
| `--sha256 <HASH>` | Expected SHA-256 of the finished file |
| `--allow-private-network` | Allow loopback/private targets (LANs and local testing only) |

### Download a batch list

```sh
lombokdownload batch queue.csv -o ./downloads \
  --concurrent-files 6 \
  --segments 4 \
  --rate-limit 20MB \
  --log-dir ./logs \
  --log-max-entries 1000 \
  --log-max-bytes 5242880
```

`.txt` and `.csv` batch files are auto-selected by extension. Batch lists accept
`.txt` (one URL per line, `#` comments) or RFC 4180 `.csv` with the header
`url,filename,subdir,sha256,connections` (only `url` is required, column order
is not significant):

```csv
url,filename,subdir,sha256,connections
"https://example.com/notes.pdf","meeting notes.pdf","docs",,
https://mirror.example.org/iso/debian.iso,,,8
https://cdn.example.com/data.zip,archive.zip,raw,e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855,4
```

Plain text list:

```text
# download overnight
https://example.com/backup-2026.tar.zst
https://mirror.example.org/iso/debian.iso
```

### Resume an interrupted download

```sh
lombokdownload resume ./downloads/big.iso.ldmeta
```

### Verify a SHA-256 digest

```sh
lombokdownload verify ./downloads/big.iso --sha256 <64-hex-digest>
```

Rate limits accept `5MB`, `512KiB` or plain bytes: decimal `KB`/`MB`/`GB`/`TB`
(powers of 1000) and binary `KiB`/`MiB`/`GiB`/`TiB` (powers of 1024).

## Language bindings

### Python (PyO3 + maturin)

```python
from lombokdownload import LombokDownloader

dl = LombokDownloader(max_concurrent_files=4, segments_per_file=8)
outcome = dl.download("https://example.com/big.iso", "./downloads")
print(outcome["bytes"], outcome["sha256_verified"])

summary = dl.download_batch_file("queue.csv", "./downloads")
print(summary["succeeded"], summary["failed"])

outcome = dl.resume("./downloads/big.iso.ldmeta")
for task in dl.task_snapshot():
    print(task["id"], task["status"], task["bytes_done"])
```

Build the extension module with `maturin develop --release` inside
`crates/lombokdownload-py`, or install a published wheel
(`pip install lombokdownload`).

### Node.js (napi-rs)

```js
const { Downloader } = require('@codinglombok/lombokdownload');

const dl = new Downloader(4, 8); // maxConcurrentFiles, segmentsPerFile
const result = await dl.download('https://example.com/big.iso', './downloads');
console.log(result.bytes, result.sha256Verified);

const batch = await dl.downloadBatchFile('queue.csv', './downloads');
console.log(batch.total, batch.succeeded, batch.failed);

dl.pauseTask(0);
dl.resumeTask(0);
console.log(dl.taskSnapshot());
console.log(dl.engineVersion());
```

### C / C++ (stable C-ABI)

```c
#include "lombokdownload.h"

LdEngine *engine = ld_engine_new(4, 4, 0, 0, 0, NULL, 0, 0);
int rc = ld_download_single(engine, "https://example.com/big.iso",
                            "./downloads", 4, NULL);
if (rc != LD_OK) {
    fprintf(stderr, "download failed: %s\n", ld_last_error());
}
ld_engine_free(engine);
```

Link with `-llombokdownload_ffi` against the shared library in
`target/release/` and include the cbindgen-generated header
`crates/lombokdownload-ffi/include/lombokdownload.h`. A complete, compilable
example lives in `crates/lombokdownload-ffi/examples/example.c`; porting notes
for Go, C#, Dart and Swift are in [docs/FFI_PORTING_GUIDE.md](docs/FFI_PORTING_GUIDE.md).

## Browser extension and Native Messaging Host

1. Build and install the host manifests:

   ```sh
   lombokdownload-nmh install --chrome-id <YOUR_EXTENSION_ID> \
                              --firefox-id lombokdownload@codinglombok.org
   ```

   This writes `codinglombok.lombokdownload.json` manifests under the standard
   Chrome/Chromium/Edge (`~/.config/google-chrome/NativeMessagingHosts`,
   `~/.config/chromium/NativeMessagingHosts`,
   `~/.config/microsoft-edge/NativeMessagingHosts`), Firefox
   (`~/.mozilla/native-messaging-hosts`) and macOS equivalents; on Windows it
   also registers an `HKCU` registry value. Exactly one of the two IDs is
   enough.

2. Load the unpacked extension from `extensions/chromium` (Manifest V3) or
   `extensions/firefox` (Manifest V2). At packaging time the release workflow
   copies `extensions/shared/` into each bundle as `shared/`; when loading an
   unpacked extension from a git checkout, copy that folder yourself
   (`cp -r extensions/shared extensions/chromium/shared`).

3. Optional flags of the host binary: `lombokdownload-nmh run --output-dir
   <DIR> --log-dir <DIR> --max-concurrent-files <1..16>`. The host writes the
   rotating activity log with `max_entries = 1000` / `max_bytes = 5242880`
   (5 MiB) when `--log-dir` is given.

The extension intercepts new browser downloads (with a default exclusion list
for pages, streams and ad domains), hands their URLs to the host over the
framed stdio protocol (32-bit native-endian length prefix, 1 MiB cap), and the
popup lets you grab all matching links from the current tab, set the
concurrency (1-16) and pause/resume tasks.

## Security model

LombokDownload assumes the URL may be hostile and the filesystem must never be
escaped:

- **SSRF** — only `http`/`https` schemes are accepted; private, loopback,
  link-local and CGNAT IP literals are rejected; hostnames are resolved through
  a custom DNS resolver (`SsrfResolver` in the engine) that refuses private
  addresses; every redirect hop is re-validated by a custom redirect policy.
  The default (`allow_private_network = false`) is the secure one.
- **Path traversal** — every filename component passes `sanitize_filename()`
  (rejects `..`, separators, NUL, Windows reserved names like `CON` and
  `COM1`); `resolve_safe_output_path()` additionally canonicalizes the deepest
  existing ancestor and verifies it stays inside the download directory.
- **TLS** — `reqwest` is built with `default-features = false` and only the
  `rustls-tls` feature: no native TLS stack, no plaintext fallback.
- **Native Messaging** — framed JSON messages are capped at 1 MiB in both
  directions, and the host only accepts connections from the extension IDs
  listed in `allowed_origins` / `allowed_extensions` of the install manifests.

See [SECURITY.md](SECURITY.md) for reporting vulnerabilities and
[docs/THREAT_MODEL.md](docs/THREAT_MODEL.md) for the full STRIDE analysis.

## Documentation

| Document | Contents |
| --- | --- |
| [docs/MASTERPLAN.md](docs/MASTERPLAN.md) | Roadmap v0.1.0 to v1.0.0, non-goals, honesty contract |
| [docs/ARCHITECTURE.md](docs/ARCHITECTURE.md) | Crate-by-crate breakdown, engine state machine, queue and logger internals |
| [docs/PROTOCOL_SPEC.md](docs/PROTOCOL_SPEC.md) | `.ldmeta` JSON schema, log line format, batch formats, NMH framing, C-ABI |
| [docs/THREAT_MODEL.md](docs/THREAT_MODEL.md) | STRIDE per component, residual risks, non-threats |
| [docs/LIBRARIES.md](docs/LIBRARIES.md) | Every workspace dependency with purpose and license audit notes |
| [docs/FFI_PORTING_GUIDE.md](docs/FFI_PORTING_GUIDE.md) | Consuming the C ABI from C/C++, Go, C#, Dart, Swift |
| [docs/I18N_GUIDE.md](docs/I18N_GUIDE.md) | Adding a language (Fluent + WebExtension locales), RTL notes |
| [docs/TESTING_STRATEGY.md](docs/TESTING_STRATEGY.md) | Test pyramid: unit, integration a-h, CLI e2e, NMH, i18n gate |
| [docs/BENCHMARKS.md](docs/BENCHMARKS.md) | Benchmark methodology (criterion + hyperfine); numbers pending first run |
| [docs/AUDIT_CHECKLIST.md](docs/AUDIT_CHECKLIST.md) | Actionable security and release audit checklist |
| [docs/FULL_SUMMARY.md](docs/FULL_SUMMARY.md) | Onboarding summary, per-stage history, glossary |
| [docs/PROGRESS.md](docs/PROGRESS.md) | Living stage/module status with verification evidence |
| [docs/TECH_DEBT.md](docs/TECH_DEBT.md) | Known compromises TD-001 to TD-015 |
| [docs/ADR/001-rust-core-and-c-abi.md](docs/ADR/001-rust-core-and-c-abi.md) | ADR: Rust core behind a stable C ABI |
| [docs/ADR/002-atomic-resume-metadata.md](docs/ADR/002-atomic-resume-metadata.md) | ADR: atomic write-then-rename `.ldmeta` |
| [docs/ADR/003-rolling-txt-log-rotation.md](docs/ADR/003-rolling-txt-log-rotation.md) | ADR: rolling `.txt` log rotation |

## License

LombokDownload is dual-licensed under the [MIT](LICENSE-MIT) and
[Apache-2.0](LICENSE-APACHE) licenses.

You may use, modify and redistribute the project under the terms of either
license, at your choice:

- **MIT** — a short, permissive license; ideal when you want maximum
  simplicity and compatibility.
- **Apache-2.0** — a permissive license with an explicit patent grant and
  contribution terms; ideal for corporate contribution and distribution.

This is the standard `MIT OR Apache-2.0` SPDX expression used across the Rust
ecosystem: every contributor agrees to the code being usable under both
licenses simultaneously, and every consumer picks whichever of the two suits
their project. Contribution to this repository implies agreement with this
dual-licensing scheme.
