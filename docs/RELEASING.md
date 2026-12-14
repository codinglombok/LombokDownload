# Releasing LombokDownload

Every published artifact is produced by CI from a version tag — nothing is
uploaded from a laptop. This guide is the runbook: what the pipelines ship,
the one-time registry setup, the release flow, and how to recover when a
publish run fails.

## What is published where

| Target | Contents | Trigger | Workflow |
| --- | --- | --- | --- |
| GitHub Releases | Archive per target (`LombokDownload-vX.Y.Z-<target>.tar.gz`/`.zip` with GUI, CLI, NMH, FFI library + header), browser-extension zips, Windows installer (Inno Setup), Debian `.deb`, `SHA256SUMS.txt` | push of a `v*.*.*` tag | `release.yml` (creates the release as a **draft**) |
| crates.io | `lombokdownload-core`, `-ffi`, `-py`, `-node`, `-cli`, `-nmh` (in dependency order; `lombokdownload-gui` stays private) | publish of the GitHub release | `publish-registries.yml` |
| PyPI | `lombokdownload` wheels for Linux x86_64/aarch64 (manylinux), macOS arm64, Windows x64 — built with maturin, uploaded via OIDC trusted publishing or the `PYPI_API_TOKEN` secret when that secret exists | publish of the GitHub release | `publish-registries.yml` |
| npm | `@codinglombok/lombokdownload` (napi binding) | publish of the GitHub release | `publish-registries.yml` |

`publish-registries.yml` also has a `workflow_dispatch` trigger — that is the
re-run path for failed publishes (see below). All of its publish steps are
idempotent: crates.io versions that already exist, PyPI wheel files that are
already uploaded and npm versions that already exist are skipped, so re-running
never produces duplicate-upload errors.

## One-time registry setup

These are repository-owner actions on the registries themselves; CI cannot do
them for you.

### PyPI (trusted publishing)

The first publish run failed with `invalid-publisher` because no trusted
publisher was registered. Register one before re-running:

1. On pypi.org, sign in with the account that should own the
   `lombokdownload` project, go to *Account settings → Publishing* and
   **Add a new pending publisher** (the project does not exist yet, so you
   pre-register it).
2. Fill in exactly these values — the OIDC claims from GitHub must match:
   - **PyPI project name**: `lombokdownload`
   - **Owner**: `codinglombok`
   - **Repository**: `LombokDownload`
   - **Workflow filename**: `publish-registries.yml`
   - **Environment**: `pypi`
3. The first successful upload creates the project and the pending publisher
   becomes its trusted publisher. Later releases upload without any changes.

The workflow declares `environment: pypi` on the PyPI jobs. GitHub creates the
environment on first use; if you want publishes to require approval, add
protection rules to it under *Settings → Environments → pypi* (a required
reviewer will gate every publish until approved).

As an alternative — or while the pending publisher is not yet registered —
publish through a classic API token instead: create a token on pypi.org
(*Account settings → API tokens*, scope: project `lombokdownload`) and add it
as the repository secret `PYPI_API_TOKEN`. The workflow prefers that secret
whenever it is set and falls back to trusted publishing (OIDC) only when it is
empty, so switching channels never requires a workflow edit.

### crates.io

1. Create an API token on crates.io (*Account settings → API tokens*) with
   the *publish-new* and *publish-update* scopes.
2. Add it as the repository secret `CARGO_REGISTRY_TOKEN`
   (*Settings → Secrets and variables → Actions*). If the secret is missing
   or empty, `cargo publish` aborts before it even packages anything
   (`error: no token found, please run cargo login` — reproduced locally in
   under a second), which kills all five retry attempts in seconds. The
   crates.io job therefore runs a preflight step first that fails fast with
   setup instructions when the secret is unset (observed on the v0.1.1 run
   of 2026-12-14).

### npm

`NPM_TOKEN` is already configured and the v0.1.0 npm publish succeeded
(2026-12-13). If it ever needs replacing: an *Automation* type token on
npmjs.com, added as the repository secret `NPM_TOKEN`.

## Release flow

1. **Bump the version.** All workspace crates share `[workspace.package]`
   `version` in `Cargo.toml` — update it and the `lombokdownload-core` entry
   under `[workspace.dependencies]`, plus `crates/lombokdownload-py/pyproject.toml`,
   `crates/lombokdownload-node/package.json`, `CITATION.cff` and the
   `CHANGELOG.md` section. Run the CI gate locally first
   (see [CONTRIBUTING.md](../CONTRIBUTING.md)).
2. **Tag.** `git tag vX.Y.Z && git push origin vX.Y.Z`.
3. **Let `release.yml` finish.** It cross-compiles the six targets, packages
   the extensions, installer and `.deb`, and creates the GitHub release as a
   **draft** with `SHA256SUMS.txt`.
4. **Publish the draft.** Review the assets on the release page and click
   *Publish*. That fires `publish-registries.yml`, which publishes crates.io →
   PyPI (4 wheels) → npm.
5. **Verify**: the crate pages on crates.io, the `lombokdownload` project on
   PyPI (wheels for all four platforms) and npmjs.com. `pip install` /
   `npm install` / `cargo add` the new version in a scratch environment.

Re-tagging is not supported: the release job deletes and recreates the draft
attached to the tag when `release.yml` re-runs, but registry versions are
immutable once uploaded — for new content always bump the patch version.

## Re-running a failed publish

If `publish-registries.yml` fails partway (a registry outage, a missing
platform wheel, …):

1. Fix the cause (see troubleshooting below).
2. Open *Actions → Publish registries → Run workflow* and run it on `main`.
   Idempotent steps skip everything already published, so the run only
   uploads what is missing.
3. `workflow_dispatch` publishes the versions currently in the manifests on
   `main`. Only re-run it while the intended version is still the current
   one; if `main` has moved on, bump the patch version and cut a new tag
   instead.

## Troubleshooting

- **PyPI: `invalid-publisher` — valid token, but no corresponding publisher.**
  The OIDC token from GitHub is fine but nothing on PyPI matches its claims.
  Check the pending publisher against the claims list in the run log:
  repository `codinglombok/LombokDownload`, workflow filename
  `publish-registries.yml`, environment `pypi`. A mismatched field
  (workflow renamed, environment changed, owner typo) causes exactly this
  error — see [PyPI's troubleshooting guide](https://docs.pypi.org/trusted-publishers/troubleshooting/).
  Observed on the v0.1.0 run of 2026-12-13 before the pending publisher was
  registered and again, identically, on the v0.1.1 run of 2026-12-14. If the
  pending publisher cannot be verified immediately, set the `PYPI_API_TOKEN`
  secret and the workflow uploads through it instead (no OIDC involved).
- **crates.io: `error: no token found, please run cargo login` — every
  attempt fails within seconds.** `cargo publish` validates the registry
  token before packaging or compiling anything, so a missing/empty
  `CARGO_REGISTRY_TOKEN` secret fails all five retry attempts in seconds and
  retrying cannot help; only setting the secret does. The crates.io job runs
  a preflight step that detects this and fails fast with setup instructions.
  Observed on the v0.1.1 run of 2026-12-14.
- **crates.io: `couldn't read src/../../../locales/<lang>/main.ftl` during
  packaging.** `include_str!` referenced files outside the crate root, which
  `cargo publish` cannot package — verification failed inside the packaged
  crate. Fixed 2026-12-13 by moving the catalogs into
  `crates/lombokdownload-core/locales/` (the GUI crate already kept its
  `.ftl` files crate-local). Rule of thumb: anything `include_str!`/`include!`
  embeds must live inside the publishing crate.
- **crates.io: `crate `X` is already published`** — the idempotent loop skips
  versions that answer HTTP 200 from the crates.io API; if you still hit this,
  the API check failed (look for a `curl` error above the failure) or the
  crate was published seconds earlier by a parallel attempt — re-run the job.
- **PyPI: `400 Client Error: File already exists`** — only possible if the
  wheel filter was bypassed; the filter step compares built wheels against
  the files pypi.org already holds for that version.
- **npm: `EP409` / already exists** — the npm job skips published versions
  via `npm view`; if you renamed the package, update the `PKG` variable.
- **Token errors** (`no upload token found`, `403` from the registry) — the
  `CARGO_REGISTRY_TOKEN` / `NPM_TOKEN` secrets are missing or expired; rotate
  them under *Settings → Secrets and variables → Actions*.
