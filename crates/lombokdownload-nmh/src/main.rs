//! `lombokdownload-nmh` — Native Messaging Host.
//!
//! Speaks the 32-bit native-endian length-prefixed JSON framing protocol on
//! stdio and bridges browser extensions to the download engine.
//!
//! Stage 0 scaffolding: the host is implemented in Stage 3.

fn main() {
    println!(
        "lombokdownload-nmh {} (workspace scaffolding — NMH arrives in Stage 3)",
        lombokdownload_core::VERSION
    );
}
