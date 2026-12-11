//! `lombokdownload-ffi` — stable C-ABI wrapper around `lombokdownload-core`.
//!
//! Exports `ld_*` functions callable from C, C++, Go, C#, Dart and Swift.
//! Stage 0 scaffolding: the FFI surface is implemented in Stage 2.

/// Crate version as declared in `Cargo.toml`.
pub const VERSION: &str = env!("CARGO_PKG_VERSION");
