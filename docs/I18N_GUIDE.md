# Internationalization Guide

LombokDownload ships 12 languages: `en`, `id`, `zh-Hans`, `es`, `ar`, `hi`,
`fr`, `de`, `ja`, `ko`, `pt`, `ru` (the exact order of
`AVAILABLE_LANGUAGES` in `crates/lombokdownload-core/src/i18n.rs`). Two
independent catalogs must always stay in perfect parity with English, and a
test gate blocks any drift.

## The two catalogs

1. **Fluent (core engine / CLI user-facing messages)** —
   `crates/lombokdownload-core/locales/<lang>/main.ftl`, embedded into the
   binary at compile time via
   `include_str!` in the `load_bundle()` match arm of
   `crates/lombokdownload-core/src/i18n.rs`.
2. **WebExtension (browser popup UI)** —
   `extensions/shared/_locales/<lang>/messages.json`, consumed by
   `chrome.i18n.getMessage` / `browser.i18n.getMessage` via the
   `data-i18n` attributes in the popup markup.

## How to add a language (example: `tr`)

### Step 1 — Fluent file with all 17 message ids

Copy `crates/lombokdownload-core/locales/en/main.ftl` to
`crates/lombokdownload-core/locales/tr/main.ftl` and translate every id.
These are the 17 ids from `en` (the completeness test compares the sets, so
none may be missing or renamed):

```text
download-start = Starting download: {$url}
download-complete = Download complete: {$url} ({$bytes} bytes)
download-failed = Download failed: {$url} — {$error}
retry-attempt = Retrying (attempt {$attempt} of {$max}): {$error}
server-file-changed = The file on the server changed; restarting from scratch: {$url}
range-not-supported = The server does not support byte ranges; using a single stream: {$url}
checksum-mismatch = Checksum mismatch: expected {$expected}, got {$actual}
checksum-ok = Checksum verified: {$file}
batch-started = Starting batch of {$count} files
batch-finished = Batch finished: {$succeeded} succeeded, {$failed} failed of {$total}
file-paused = Task {$id} paused
file-resumed = Task {$id} resumed
concurrency-updated = Concurrent downloads set to {$max}
log-rotated = Log rotated to {$file}
ssrf-blocked = Blocked a private-network target: {$url}
path-traversal-blocked = Blocked an unsafe output path: {$path}
resume-started = Resuming download: {$url}
```

Rules:

- Keep every `{$variable}` name identical to the English source
  (`$url`, `$bytes`, `$error`, `$attempt`, `$max`, `$expected`, `$actual`,
  `$file`, `$count`, `$succeeded`, `$failed`, `$total`, `$id`, `$path`).
  Variable *order* may follow the grammar of your language; names may not
  change.
- No empty values; comments (lines starting with `#`) are allowed and ignored.
- Keep each message on one line (the generated files use single lines; the
  completeness parser accepts indented continuations but the shipped files do
  not use them).

### Step 2 — WebExtension catalog with all 22 keys

Copy `extensions/shared/_locales/en/messages.json` to
`extensions/shared/_locales/tr/messages.json` and translate the 22 keys:

`extName`, `extDesc`, `popupTitle`, `hostStatusTitle`, `concurrentLabel`,
`concurrentHelp`, `saveButton`, `savedMsg`, `grabFilterLabel`, `grabButton`,
`grabbingMsg`, `grabFound`, `grabSent`, `statusTitle`, `statusEmpty`,
`taskStateQueued`, `taskStateRunning`, `taskStatePaused`,
`taskStateCompleted`, `taskStateFailed`, `pauseButton`, `resumeButton`.

Rules:

- The `placeholders` object of `grabFound` and `grabSent` must stay exactly
  as in English (`"count": {"content": "$1"}`); translate only the `message`
  text and keep the `$COUNT$` reference inside it, e.g.
  `"message": "$COUNT$ links found."`.
- Every key must have a non-empty `message`.

### Step 3 — Register the language in the core

In `crates/lombokdownload-core/src/i18n.rs`:

1. Add `"tr"` to `AVAILABLE_LANGUAGES` (order defines the display order).
2. Add a match arm in `load_bundle()`:
   `"tr" => include_str!("../locales/tr/main.ftl"),`

`normalize()` and `I18n::new()` pick up the new tag automatically
(`tr-TR` requests resolve to `tr` via base-language matching; unknown tags
fall back to `en`).

### Step 4 — Run the completeness gate

```sh
cargo test -p lombokdownload-core --test i18n_completeness
```

The gate (`crates/lombokdownload-core/tests/i18n_completeness.rs`, 5 tests)
fails when any of the following is wrong, for any language:

- `fluent_message_ids_and_variables_match_english` — the message-ID set must
  equal the English set, every message must carry the same `$variable` names,
  no empty translations.
- `fluent_runtime_translates_every_language` — the real runtime `I18n` must
  resolve **every** message id for every language (no gaps, no raw ids
  leaking through).
- `webextension_locales_match_english` — `_locales` key sets must equal the
  English set and placeholder names must match per key.
- `text_direction_metadata` — `ar` is RTL, everything else LTR.
- `error_display_is_language_independent` — structured error information
  survives translation.

CI runs this gate explicitly on every push
([.github/workflows/ci.yml](../.github/workflows/ci.yml)), so an incomplete
catalog cannot merge.

## RTL notes

Arabic (`ar`) is the only right-to-left language. The code marks it through
`text_direction(lang)` returning `TextDirection::Rtl` for `ar` and any
`ar-*` tag (via `normalize()`); UIs consuming the messages (the popup, a
future CLI shell) use this to set `dir="rtl"` — the Fluent strings themselves
are never mirrored by hand. All other languages report
`TextDirection::Ltr`.

## Placeholder syntax

- **Fluent** uses `{$var}`: the variables passed to `I18n::t(msg_id, vars)`
  as `&[("url", "..."), ...]`. Unknown variables are simply not substituted;
  missing required ones produce a Fluent error message but never a panic.
  Bundles are built with `set_use_isolating(false)` so CLI output stays free
  of Unicode isolation marks.
- **WebExtension** uses `$NAME$` (upper-case, e.g. `$COUNT$`) declared under
  `placeholders` with `content: "$1"`; the popup substitutes it with
  `String.prototype.replace` (`popup.js`).

## Translation quality bar

- Translate meaning, not words: "crash-safe resume" becomes the natural
  product term in your language, not a literal of "crash" + "safe" + "resume".
- Keep technical literals as literals: URLs, byte counts, HTTP status words
  and SHA-256 are never localized; messages may embed them unchanged.
- Keep tone consistent: short, imperative, user-facing. Engine messages go to
  logs and CLI output — no marketing language.
- Terminology consistency across the catalog: the same English word maps to
  the same translation everywhere (`download`, `checksum`, `batch`).
- Punctuation follows your language's conventions; variable placeholders
  (`{$url}` / `$COUNT$`) remain verbatim inside the sentence.
- If a concept has no established translation (e.g. "work-stealing"), keep
  the English term — reviewers prefer a stable loanword over an invented
  paraphrase.

The acceptance bar is the completeness gate plus review by a maintainer; for
large structural changes to the message set, open an ADR per
[../GOVERNANCE.md](../GOVERNANCE.md) first.
