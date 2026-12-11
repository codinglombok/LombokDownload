# LombokDownload — de
# Core engine / CLI user-facing messages (Project Fluent).

download-start = Download wird gestartet: {$url}
download-complete = Download abgeschlossen: {$url} ({$bytes} Bytes)
download-failed = Download fehlgeschlagen: {$url} — {$error}
retry-attempt = Neuer Versuch (Versuch {$attempt} von {$max}): {$error}
server-file-changed = Die Datei auf dem Server hat sich geändert; Neustart von vorn: {$url}
range-not-supported = Der Server unterstützt keine Bytebereiche; einzelner Datenstrom: {$url}
checksum-mismatch = Prüfsumme stimmt nicht überein: erwartet {$expected}, erhalten {$actual}
checksum-ok = Prüfsumme überprüft: {$file}
batch-started = Stapel mit {$count} Dateien wird gestartet
batch-finished = Stapel abgeschlossen: {$succeeded} erfolgreich, {$failed} fehlgeschlagen von {$total}
file-paused = Aufgabe {$id} pausiert
file-resumed = Aufgabe {$id} fortgesetzt
concurrency-updated = Gleichzeitige Downloads auf {$max} gesetzt
log-rotated = Protokoll rotiert zu {$file}
ssrf-blocked = Ziel im privaten Netzwerk blockiert: {$url}
path-traversal-blocked = Unsicherer Ausgabepfad blockiert: {$path}
resume-started = Download wird fortgesetzt: {$url}
