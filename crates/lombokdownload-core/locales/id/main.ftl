# LombokDownload — id
# Core engine / CLI user-facing messages (Project Fluent).

download-start = Memulai unduhan: {$url}
download-complete = Unduhan selesai: {$url} ({$bytes} bita)
download-failed = Unduhan gagal: {$url} — {$error}
retry-attempt = Mencoba lagi (percobaan {$attempt} dari {$max}): {$error}
server-file-changed = Berkas di server berubah; memulai ulang dari awal: {$url}
range-not-supported = Server tidak mendukung rentang bita; memakai aliran tunggal: {$url}
checksum-mismatch = Checksum tidak cocok: diharapkan {$expected}, didapat {$actual}
checksum-ok = Checksum terverifikasi: {$file}
batch-started = Memulai batch berisi {$count} berkas
batch-finished = Batch selesai: {$succeeded} berhasil, {$failed} gagal dari {$total}
file-paused = Tugas {$id} dijeda
file-resumed = Tugas {$id} dilanjutkan
concurrency-updated = Unduhan serentak diatur ke {$max}
log-rotated = Log dirotasi ke {$file}
ssrf-blocked = Memblokir target jaringan privat: {$url}
path-traversal-blocked = Memblokir jalur keluaran tidak aman: {$path}
resume-started = Melanjutkan unduhan: {$url}
