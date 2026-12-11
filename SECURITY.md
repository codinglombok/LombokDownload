# Security Policy

LombokDownload is a download tool: it fetches attacker-influenceable URLs and
writes attacker-named files to disk. Security is therefore a feature, not an
afterthought. This page explains what is supported, how to report a
vulnerability privately, and which mitigations are already implemented.

## Supported versions

| Version | Supported |
| --- | --- |
| 0.1.x | Yes — security fixes are released as patch versions on the current minor line |

Only the latest `0.1.x` release receives security updates. Older tags are not
patched; please upgrade to the newest release before reporting.

## How to report a vulnerability

**Please do not report security vulnerabilities through public GitHub issues,
discussions, or pull requests.**

Instead, open a private GitHub security advisory on this repository:
<https://github.com/codinglombok/LombokDownload/security/advisories/new>.
Security advisories are visible only to you and the maintainers until we
publish them, and they let us coordinate a fix without exposing details.

When reporting, please include:

- The affected component (core engine, CLI, NMH host, Python/Node bindings,
  FFI layer, browser extension) and, if possible, the crate and function.
- The version or commit you tested against.
- A minimal reproduction (URL, batch file, NMH message, or command line).
- The impact you believe an attacker achieves, and any preconditions
  (for example `allow_private_network = true`).

If you need to reach the maintainers without a GitHub account, open an issue
requesting a private channel and a maintainer will follow up; the primary
reporting path is always the private security advisory.

## Scope

In scope:

- Any code under `crates/` (engine, security layer, FFI, bindings, CLI, NMH).
- The browser extensions under `extensions/` and the native-messaging
  protocol between extension and host.
- The build/packaging workflow (`Cargo.toml`, `deny.toml`, `.github/workflows/`)
  insofar as it could ship compromised artifacts.

Out of scope:

- Vulnerabilities that require the user to deliberately opt into the documented
  escape hatch `allow_private_network = true` and then attack their own local
  network (the flag exists for LAN and test setups and is documented as
  insecure-by-purpose).
- Bugs in third-party registries (crates.io, PyPI, npm) themselves.
- Social engineering of end users (we can fix code, not phishing).

## Threat mitigations implemented

The following defenses already exist in code (each named item can be found in
the referenced source file):

### SSRF (server-side request forgery)

Implemented in `crates/lombokdownload-core/src/security.rs` and
`crates/lombokdownload-core/src/engine.rs`, layered so a single mistake does
not open the internal network:

1. **Scheme allow-list** — `validate_url_security()` accepts only `http` and
   `https`; `file://`, `ftp://`, `gopher://` and every exotic scheme are
   rejected before any connection is attempted.
2. **Private IP literals** — `is_private_ip()` classifies loopback (IPv4 and
   IPv6, including IPv4-mapped IPv6), RFC 1918 private ranges, link-local,
   CGNAT `100.64.0.0/10`, the benchmark range `198.18.0.0/15`, unspecified and
   broadcast addresses; private-literal hosts are rejected unless
   `allow_private_network = true`.
3. **DNS-resolved hostnames** — `validate_url_security_resolved()` and the
   engine's custom `SsrfResolver` (a `reqwest::dns::Resolve` implementation)
   resolve every hostname and refuse any answer pointing at a private address,
   which also covers DNS rebinding of hostnames.
4. **Redirect validation** — `ssrf_redirect_policy()` re-checks scheme and
   private-IP-literal hosts on every redirect hop and caps redirects at 10, so
   a public URL cannot be used as a trampoline into the internal network.

### Path traversal

Implemented in `crates/lombokdownload-core/src/security.rs`:

1. `sanitize_filename()` **rejects** (never silently rewrites) NUL bytes, `..`
   references, `/` and `\` separators, and Windows reserved device names
   (`CON`, `PRN`, `AUX`, `NUL`, `COM1-9`, `LPT1-9`, including extension
   variants such as `CON.txt`); awkward-but-legal characters are replaced and
   names are truncated to 200 characters.
2. `resolve_safe_output_path()` refuses absolute paths, drive-letter prefixes
   and any `..`/`.` component, sanitizes each path component, and finally
   canonicalizes the deepest existing ancestor of the target and verifies it
   stays inside the canonicalized download directory (symlink escape guard).

### TLS

`reqwest` is built with `default-features = false` and only the
`rustls-tls` feature (see the workspace `Cargo.toml`): there is no native TLS
backend, no opportunistic plaintext downgrade, and `http` remains a valid
scheme only when the user explicitly provides an `http://` URL.

### Native Messaging Host

Implemented in `crates/lombokdownload-nmh`:

1. **1 MiB frame cap** — `MAX_MESSAGE_BYTES = 1_048_576`; oversized frames are
   rejected before the body is read, in both directions.
2. **Origin allow-list** — the `install` subcommand writes host manifests whose
   `allowed_origins` (Chrome/Edge/Chromium) or `allowed_extensions` (Firefox)
   contain only the extension IDs supplied by the user at install time; the
   browser itself refuses to launch the host for any other extension.
3. **Structured dispatch** — every request goes through
   `handle_message()` with an explicit method table; unknown methods and
   malformed JSON produce JSON-RPC-style error responses, never shell-outs.

### Crash-safety and data integrity

- `.ldmeta` resume state is written with the atomic write-then-rename pattern
  (tmp file, `sync_all()`, `rename()`) so a crash cannot corrupt the state used
  for byte-exact resume; a corrupt file is discarded and the download restarts.
- Resume validates the server file via `If-Range` (ETag preferred,
  Last-Modified fallback) and refuses to continue when the file changed or the
  on-disk size does not match the declared total.
- Optional SHA-256 verification of the finished file.

## Response timeline

We commit to the following response targets for reports filed through the
private security advisory flow:

1. **48 hours** — acknowledgement of your report (if you receive no
   acknowledgement in that window, ping the advisory or open an issue asking
   for a private channel).
2. **7 days** — an initial assessment: affected versions, severity, and a
   concrete fix or mitigation plan.
3. **90 days** — a fix released in a patch version (or, if a fix is not
   feasible in that window, an explicit documented mitigation and interim
   guidance). We will keep you informed throughout and credit you in the
   advisory unless you prefer to stay anonymous.

## Disclosure policy

We follow coordinated disclosure: the advisory stays private while the fix is
developed, is published together with the patched release, and credits the
reporter. We do not pursue legal action against good-faith research that
respects this policy, avoids privacy violations and data destruction, and uses
the documented reporting channel.
