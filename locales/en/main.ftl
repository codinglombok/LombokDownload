# LombokDownload — en
# Core engine / CLI user-facing messages (Project Fluent).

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
