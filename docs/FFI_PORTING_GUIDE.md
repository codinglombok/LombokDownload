# FFI Porting Guide

How to consume the LombokDownload C ABI from C, C++, Go, C#, Dart and Swift.
The authoritative surface is the cbindgen-generated header
[`crates/lombokdownload-ffi/include/lombokdownload.h`](../crates/lombokdownload-ffi/include/lombokdownload.h)
and its source [`crates/lombokdownload-ffi/src/lib.rs`](../crates/lombokdownload-ffi/src/lib.rs);
a complete compilable C program lives at
[`crates/lombokdownload-ffi/examples/example.c`](../crates/lombokdownload-ffi/examples/example.c).
Status codes and per-function semantics are specified in
[PROTOCOL_SPEC.md](PROTOCOL_SPEC.md) section 5.

## Header consumption

The library is built as a cdylib/staticlib trio (`crate-type = ["rlib",
"cdylib", "staticlib"]`, lib name `lombokdownload_ffi`). After a build:

- shared library: `target/debug/` or `target/release/` —
  `liblombokdownload_ffi.so` (Linux), `liblombokdownload_ffi.dylib` (macOS),
  `lombokdownload_ffi.dll` (Windows) plus the import lib
  `lombokdownload_ffi.dll.lib` (MSVC);
- static archive: `liblombokdownload_ffi.a` / `lombokdownload_ffi.lib`.

Build the library and compile the example (Linux/macOS, as CI does in
[.github/workflows/ci.yml](../.github/workflows/ci.yml)):

```sh
cargo build --release -p lombokdownload-ffi

gcc crates/lombokdownload-ffi/examples/example.c \
    -I crates/lombokdownload-ffi/include \
    -L target/release -llombokdownload_ffi -lpthread -ldl -lm \
    -o example
LD_LIBRARY_PATH=target/release ./example <url> <output-dir> [batch.txt]
```

Toolchain command lines:

| Toolchain | Compile + link |
| --- | --- |
| gcc / clang (Linux, macOS) | `gcc app.c -I crates/lombokdownload-ffi/include -L target/release -llombokdownload_ffi -lpthread -ldl -lm -o app` (macOS: drop `-ldl`; add `-Wl,-rpath,@executable_path` or use `install_name_tool`) |
| MSVC (cl.exe) | `cl app.c /I crates\lombokdownload-ffi\include /link target\release\lombokdownload_ffi.dll.lib` (copy `lombokdownload_ffi.dll` next to the executable) |
| MinGW / gcc (Windows) | `gcc app.c -I crates/lombokdownload-ffi/include -L target/release -llombokdownload_ffi -o app` (copy the DLL next to the executable) |

C++ consumers include the same C header (it is C-only, generated with
`language = "C"`); wrap it in `extern "C"` only if you re-declare symbols
yourself. The header exports the `LdStatus` enum, the opaque
`struct LdEngine` typedef, and the seven functions listed in
[PROTOCOL_SPEC.md](PROTOCOL_SPEC.md) — nothing else is ABI-stable.

## Memory rules: who frees what

The boundary is asymmetric by design:

1. **`ld_engine_new` returns an owned handle.** You own it until you call
   `ld_engine_free(engine)`. `ld_engine_free(NULL)` is a no-op; after the call
   the pointer is invalid and must not be reused. Freeing also shuts down the
   handle's own tokio runtime.
2. **`ld_last_error()` is not owned.** The pointer is thread-local and stays
   valid only until the next `ld_*` call on the same thread. Never free it,
   never stash it across calls — copy it into your own buffer immediately if
   you need it later.
3. **`ld_string_free()` exists for strings the library returns.** If a future
   or binding-provided function hands you a `char *` from Rust, free it with
   `ld_string_free(p)` — never with `free()` from libc and never with
   language-native deallocators, because the allocation came from the Rust
   allocator inside the cdylib.
4. **Strings you pass in are borrowed.** `url`, `output_dir`, `batch_path`,
   `sha256`, `log_dir` are read as NUL-terminated UTF-8 during the call; you
   keep ownership and free them your own way afterwards.

Threading note: error slots are thread-local. If you call `ld_*` functions
from multiple threads, each thread sees its own last error; the engine handle
itself is safe to share (`DownloadEngine` is `Arc`-backed and `Sync`).

## Panic safety

Every exported function wraps its body in `std::panic::catch_unwind`. A Rust
panic (which would otherwise be undefined behavior across the C boundary)
becomes:

- return value `LD_ERR_PANIC` (3) for the functions returning `int`, or
- a `NULL` return from `ld_engine_new` with the message
  `"panic inside ld_engine_new"` in `ld_last_error()`.

Null or invalid arguments never panic: they return `LD_ERR_INVALID_ARG` with
a message such as `"engine handle must not be null"`. The unit test
`null_engine_is_rejected_without_panic` pins this behavior.

## Status-code handling pattern

```c
int rc = ld_download_single(engine, url, out_dir, 4, NULL);
if (rc != LD_OK) {
    fprintf(stderr, "download failed (rc=%d): %s\n", rc, ld_last_error());
}
```

| Code | Meaning | Typical cause |
| --- | --- | --- |
| `LD_OK` (0) | Success | `ld_last_error()` carries an informational message (bytes, output path, batch summary) |
| `LD_ERR_INVALID_ARG` (1) | Bad argument | Null engine/string, `InvalidUrl`, `InvalidConfig` |
| `LD_ERR_ENGINE` (2) | Engine error | Network failure, `SsrfBlocked`, `PathTraversalAttempt`, checksum mismatch, batch with failures |
| `LD_ERR_PANIC` (3) | Rust panic caught | Bug — please report it (see [../SECURITY.md](../SECURITY.md) for security-relevant reports) |
| `LD_ERR_PARSE` (4) | Batch parse error | Malformed `.txt`/`.csv`, wrong scheme, bad sha256 or connections column |
| `LD_ERR_IO` (5) | Filesystem error | Unreadable batch file, unwritable output directory |

## Single vs batch download flows

### Single download

```c
LdEngine *engine = ld_engine_new(4, 4, 0, 0, 0, NULL, 0, 0);
if (!engine) { /* ld_last_error() has the cause */ }
int rc = ld_download_single(engine, "https://example.com/big.iso",
                            "./downloads", 4, NULL);
ld_engine_free(engine);
```

- `connections = 0` means "use the engine default (`segments_per_file`)";
  values `> 32` are clamped by the engine into `1..=32`.
- The call blocks until the download finished (including resume attempt from
  an existing `.ldmeta`, SHA-256 verification when `sha256 != NULL`, and
  metadata cleanup). Runs on the handle's internal runtime via
  `block_on`, so it is safe to call from any thread.

### Batch flow (two phases)

```c
LdEngine *engine = ld_engine_new(3, 4, 0, 0, 0, NULL, 0, 0);
if (ld_engine_enqueue_batch_file(engine, "queue.csv", "./downloads") == LD_OK) {
    int rc = ld_engine_start(engine);
    if (rc != LD_OK) fprintf(stderr, "batch had failures: %s\n", ld_last_error());
}
ld_engine_free(engine);
```

- `ld_engine_enqueue_batch_file` parses (`.csv` by extension, else `.txt`)
  and stores the entries; it does not download anything. Parse errors are
  `LD_ERR_PARSE` with the offending line number in `ld_last_error()`.
- `ld_engine_start` runs the stored list through the bounded batch queue and
  consumes it; returns `LD_OK` only when **every** entry succeeded, otherwise
  `LD_ERR_ENGINE` with `"batch finished: N succeeded, M failed of K"` in
  `ld_last_error()`.

Pause/resume and task snapshots are not part of the v0.1.0 C surface; use the
Python or Node bindings if you need `pause_task` / `task_snapshot`
programmatically.

## Go (cgo)

```go
package main

/*
#cgo LDFLAGS: -llombokdownload_ffi -lpthread -ldl -lm
#cgo CFLAGS: -I${SRCDIR}/ffi
#include "lombokdownload.h"
*/
import "C"
import (
    "fmt"
    "unsafe"
)

func main() {
    engine := C.ld_engine_new(4, 4, 0, 0, 0, nil, 0, 0)
    if engine == nil {
        panic("ld_engine_new failed: " + C.GoString(C.ld_last_error()))
    }
    defer C.ld_engine_free(engine)

    url := C.CString("https://example.com/big.iso")
    defer C.free(unsafe.Pointer(url)) // our allocation: Go frees it
    out := C.CString("./downloads")
    defer C.free(unsafe.Pointer(out))

    rc := C.ld_download_single(engine, url, out, 4, nil)
    if rc != C.LD_OK {
        fmt.Println("failed:", C.GoString(C.ld_last_error()))
    }
}
```

Notes:

- Build the cgo package with `CGO_ENABLED=1`, the header at
  `${SRCDIR}/ffi/lombokdownload.h` (copy it into your module or set
  `CFLAGS` to the repo include dir), and `-L` pointing at
  `target/release` via `#cgo LDFLAGS: -L/path/to/target/release`.
- `C.CString` allocations are yours — free them with `C.free`; the
  `ld_last_error()` pointer is never owned.
- cgo calls run on a Go-managed thread each time; `ld_last_error()` is
  thread-local, so read it immediately after the failing call.

## C# (P/Invoke)

```csharp
using System;
using System.Runtime.InteropServices;

internal static class LombokDownload
{
    private const string Lib = "lombokdownload_ffi";

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern IntPtr ld_engine_new(
        uint maxConcurrentFiles, uint segmentsPerFile,
        ulong globalRateLimitBps, ulong perFileRateLimitBps,
        int allowPrivateNetwork, string logDir,
        uint logMaxEntries, ulong logMaxBytes);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern int ld_download_single(IntPtr engine,
        [MarshalAs(UnmanagedType.LPStr)] string url,
        [MarshalAs(UnmanagedType.LPStr)] string outputDir,
        uint connections, string sha256);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern int ld_engine_enqueue_batch_file(IntPtr engine,
        string batchPath, string outputDir);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern int ld_engine_start(IntPtr engine);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern IntPtr ld_last_error();

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void ld_engine_free(IntPtr engine);

    public static void Main()
    {
        IntPtr engine = ld_engine_new(4, 4, 0, 0, 0, null, 0, 0);
        try
        {
            int rc = ld_download_single(engine, "https://example.com/big.iso",
                                        "./downloads", 4, null);
            if (rc != 0)
            {
                string msg = Marshal.PtrToStringAnsi(ld_last_error());
                Console.Error.WriteLine($"download failed: {msg}");
            }
        }
        finally
        {
            ld_engine_free(engine);
        }
    }
}
```

- Map `LdEngine*` to `IntPtr` and always free in `finally`.
- `ld_last_error()` returns `IntPtr`; decode with `Marshal.PtrToStringAnsi`
  only if the message is ASCII, or `PtrToStringUTF8` for full UTF-8
  (messages can contain paths with non-ASCII characters).
- On Windows place `lombokdownload_ffi.dll` next to the executable or add its
  directory to `PATH`; on Linux/macOS set `LD_LIBRARY_PATH` / rpath
  accordingly. `uint64_t` maps to `ulong` (C# `ulong` is 64-bit), `int32`
  return codes map to `int`.

## Dart (FFI)

```dart
import 'dart:ffi';
import 'dart:io';

final class LdEngine extends Opaque {}

typedef EngineNewNative = Pointer<LdEngine> Function(
    Uint32, Uint32, Uint64, Uint64, Int32, Pointer<Utf8>, Uint32, Uint64);
typedef DownloadSingleNative = Int32 Function(
    Pointer<LdEngine>, Pointer<Utf8>, Pointer<Utf8>, Uint32, Pointer<Utf8>);
typedef LastErrorNative = Pointer<Utf8> Function();
typedef EngineFreeNative = Void Function(Pointer<LdEngine>);

void main() {
  final dylib = DynamicLibrary.open('liblombokdownload_ffi.so');
  final engineNew = dylib.lookupFunction<EngineNewNative, EngineNewNative>(
      'ld_engine_new');
  final downloadSingle =
      dylib.lookupFunction<DownloadSingleNative, DownloadSingleNative>(
          'ld_download_single');
  final lastError = dylib
      .lookupFunction<LastErrorNative, LastErrorNative>('ld_last_error');
  final engineFree = dylib
      .lookupFunction<EngineFreeNative, EngineFreeNative>('ld_engine_free');

  final engine = engineNew(4, 4, 0, 0, 0, nullptr, 0, 0);
  try {
    final url = 'https://example.com/big.iso'.toNativeUtf8();
    final dir = './downloads'.toNativeUtf8();
    final rc = downloadSingle(engine, url, dir, 4, nullptr);
    print(rc == 0 ? 'ok' : lastError().toDartString());
  } finally {
    engineFree(engine);
  }
}
```

- Requires `package:ffi` for `Utf8` / `toNativeUtf8` / `toDartString`;
  those allocations are freed by `calloc` discipline of your choice — the
  `ld_last_error()` pointer itself is never owned.
- On Android/iOS the cdylib must be shipped inside the app bundle and opened
  by its bundled name (`liblombokdownload_ffi.so` on Android,
  `liblombokdownload_ffi.dylib` on iOS).

## Swift

Swift consumes the same header through a bridging header (or a module map)
and then calls the functions directly:

1. Add the header directory to the target's
   `cSettings.safePath("crates/lombokdownload-ffi/include")` (SwiftPM) or the
   Xcode bridging header: `#import "lombokdownload.h"`.
2. Link against the built cdylib; on Apple platforms `liblombokdownload_ffi.dylib`
   must be codesigned and embedded in the app bundle (`@rpath`).
3. The header maps to Swift as an enum `LdStatus`, an opaque
   `LdEngine` struct and free functions — for example:

```swift
let engine = ld_engine_new(4, 4, 0, 0, 0, nil, 0, 0)
defer { ld_engine_free(engine) }
let rc = ld_download_single(engine, url, outDir, 4, nil)
if rc != LD_OK {
    print("failed:", String(cString: ld_last_error()))
}
```

- Never import the Rust types directly; only the C surface is stable.
- `ld_last_error()` is thread-local in Swift too: read it right after the
  failing call on the same thread/queue.

## Versioning and ABI stability

- The C surface is intentionally minimal and frozen for 0.1.x: seven
  functions, one enum, one opaque struct. New capabilities (pause, snapshots)
  will be added as new functions, never as changed signatures.
- `LdStatus` numeric values are part of the contract and covered by a unit
  test (`status_codes_are_stable`).
- The header is regenerated on every build (`build.rs` keeps the existing
  file when cbindgen fails, so a stale header is never silently broken); CI
  asserts the header exists and compiles the C example against it.
