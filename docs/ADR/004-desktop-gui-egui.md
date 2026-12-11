# ADR-004: Desktop GUI on egui/eframe

- **Status:** Accepted
- **Date:** 2026-12-11 (Stage 7)

## Context

Stages 0–6 delivered the engine, bindings, CLI, Native Messaging Host,
extensions and packaging — but no windowed front end. The product goal is an
IDM/FDM-style desktop download manager on Windows and Linux: install it, open a
window, paste URLs, watch per-file progress, pause/resume. The engine is Rust
with a `tokio` async core, so the GUI must drive it from a UI event loop while
downloads run concurrently. Candidate stacks were:

1. **Tauri** (Rust backend + webview frontend) — smallest installer, but needs
   `webkit2gtk`/WebView2 system libraries; Linux cross-compilation (e.g.
   `aarch64` via `cross`) becomes fragile and the frontend is a second stack.
2. **GTK (gtk-rs)** — native on Linux, but heavy C-library link-time
   dependencies on Windows CI and a large unsafe surface.
3. **Electron** — a full Node/Chromium runtime for a downloader; rejected on
   footprint alone.
4. **egui/eframe (glow renderer)** — pure Rust end to end, no link-time
   system libraries on any of the six release targets (`x11-dl`/`wayland`
   `dlopen` at runtime), compiles under `cross` for `aarch64`, and calls
   `lombokdownload-core` directly as a workspace dependency — no FFI hop.

## Decision

1. New workspace member `crates/lombokdownload-gui` on **egui/eframe 0.29**
   (glow renderer, `x11` + `wayland` features) with the window hidden from the
   console on Windows release builds
   (`#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]`).
2. The GUI is a thin adapter, same rule as every other front end: a private
   two-worker `tokio` runtime spawns `engine.download()` jobs; the UI thread
   polls `engine.task_snapshot()` every 150 ms and calls the synchronous
   `pause_task`/`resume_task`/`set_max_concurrent_files` engine methods
   directly. No engine logic is duplicated.
3. UI strings ship as the GUI's own embedded Fluent resources
   (`crates/lombokdownload-gui/locales/gui/*.ftl`) for the same 12 languages
   as the core, with the identical `en` fallback strategy
   (ADR to core i18n), and a test asserts every label exists in every
   language.
4. Desktop packaging: `cargo-deb` metadata produces the Debian package
   (`.deb` with `.desktop` + icon), an Inno Setup script
   (`packaging/windows/lombokdownload-gui.iss`) produces the Windows
   installer, and both are built by new jobs in `release.yml`; the GUI binary
   joins the six-platform portable archives.

## Consequences

- One language, one binary: the GUI compiles in the same workspace gate
  (`cargo clippy --workspace --all-targets -- -D warnings`), and releases stay
  reproducible from the same toolchain.
- egui does not do complex-script shaping (Arabic joins, Devanagari
  conjuncts), so `ar`/`hi` translations are shipped but render with imperfect
  glyph shaping until a shaping-enabled text pipeline lands — tracked as
  TD-016 rather than silently dropping the locales.
- Settings persistence is deliberately minimal (one JSON file in the OS config
  directory); the queue itself is not persisted across restarts (TD-017).
- A macOS `.app`/`.dmg` and Android (APK) packaging remain future work
  (TD-018); the portable archive already ships the macOS binary.
