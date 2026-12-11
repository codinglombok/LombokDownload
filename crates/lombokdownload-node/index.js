// Loader for the napi-rs native binding of LombokDownload.
// `npm run build` (napi build) produces lombokdownload.node; debug builds of
// the Rust crate produce liblombokdownload_node.so/dll/dylib, which is also
// accepted so plain `cargo build` output is testable.
const { existsSync, readdirSync } = require('fs');
const { join } = require('path');

function loadBinding() {
  const here = __dirname;
  const candidates = ['lombokdownload.node', 'index.node'];
  for (const name of candidates) {
    const p = join(here, name);
    if (existsSync(p)) return require(p);
  }
  // Fall back to a cargo debug target directory if one is nearby.
  const targetDebug = join(here, '..', '..', '..', 'target', 'debug');
  if (existsSync(targetDebug)) {
    for (const f of readdirSync(targetDebug)) {
      if (f.startsWith('liblombokdownload_node')) return require(join(targetDebug, f));
    }
  }
  throw new Error(
    "lombokdownload native binding not found; build it with `napi build` or `cargo build -p lombokdownload-node`"
  );
}

module.exports = loadBinding();
