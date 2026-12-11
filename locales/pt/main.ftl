# LombokDownload — pt
# Core engine / CLI user-facing messages (Project Fluent).

download-start = Iniciando download: {$url}
download-complete = Download concluído: {$url} ({$bytes} bytes)
download-failed = Falha no download: {$url} — {$error}
retry-attempt = Tentando novamente (tentativa {$attempt} de {$max}): {$error}
server-file-changed = O arquivo no servidor mudou; reiniciando do zero: {$url}
range-not-supported = O servidor não suporta intervalos de bytes; usando fluxo único: {$url}
checksum-mismatch = Checksum não confere: esperado {$expected}, obtido {$actual}
checksum-ok = Checksum verificado: {$file}
batch-started = Iniciando lote de {$count} arquivos
batch-finished = Lote concluído: {$succeeded} com sucesso, {$failed} falhas de {$total}
file-paused = Tarefa {$id} pausada
file-resumed = Tarefa {$id} retomada
concurrency-updated = Downloads simultâneos definidos para {$max}
log-rotated = Log rotacionado para {$file}
ssrf-blocked = Destino de rede privada bloqueado: {$url}
path-traversal-blocked = Caminho de saída inseguro bloqueado: {$path}
resume-started = Retomando download: {$url}
