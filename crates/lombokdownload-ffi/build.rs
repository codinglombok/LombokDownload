//! Generates `include/lombokdownload.h` from the exported `ld_*` symbols
//! using cbindgen. `Bindings::write_to_file` only rewrites the file when its
//! content actually changed, which keeps cargo rebuild loops away.

use std::env;
use std::path::PathBuf;

fn main() {
    let crate_dir = env::var("CARGO_MANIFEST_DIR").expect("CARGO_MANIFEST_DIR");
    let config = cbindgen::Config::from_file(PathBuf::from(&crate_dir).join("cbindgen.toml"))
        .expect("cbindgen.toml");

    let out_path = PathBuf::from(&crate_dir)
        .join("include")
        .join("lombokdownload.h");

    match cbindgen::generate_with_config(&crate_dir, config) {
        Ok(header) => {
            header.write_to_file(&out_path);
        }
        Err(e) => {
            // A stale header is better than a broken build: keep the old one
            // and only fail when there is nothing to fall back to.
            if !out_path.is_file() {
                panic!("cbindgen failed and no header exists yet: {e}");
            }
            println!("cargo:warning=cbindgen failed, keeping existing header: {e}");
        }
    }
}
