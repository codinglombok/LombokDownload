# LombokDownload — es
# Core engine / CLI user-facing messages (Project Fluent).

download-start = Iniciando descarga: {$url}
download-complete = Descarga completada: {$url} ({$bytes} bytes)
download-failed = Descarga fallida: {$url} — {$error}
retry-attempt = Reintentando (intento {$attempt} de {$max}): {$error}
server-file-changed = El archivo del servidor cambió; reiniciando desde cero: {$url}
range-not-supported = El servidor no admite rangos de bytes; usando una única secuencia: {$url}
checksum-mismatch = Suma de comprobación incorrecta: se esperaba {$expected}, se obtuvo {$actual}
checksum-ok = Suma de comprobación verificada: {$file}
batch-started = Iniciando lote de {$count} archivos
batch-finished = Lote terminado: {$succeeded} con éxito, {$failed} fallidos de {$total}
file-paused = Tarea {$id} en pausa
file-resumed = Tarea {$id} reanudada
concurrency-updated = Descargas simultáneas establecidas en {$max}
log-rotated = Registro rotado a {$file}
ssrf-blocked = Bloqueado un destino de red privada: {$url}
path-traversal-blocked = Bloqueada una ruta de salida insegura: {$path}
resume-started = Reanudando descarga: {$url}
