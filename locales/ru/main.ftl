# LombokDownload — ru
# Core engine / CLI user-facing messages (Project Fluent).

download-start = Начата загрузка: {$url}
download-complete = Загрузка завершена: {$url} ({$bytes} байт)
download-failed = Ошибка загрузки: {$url} — {$error}
retry-attempt = Повторная попытка ({$attempt} из {$max}): {$error}
server-file-changed = Файл на сервере изменился; начинаем заново: {$url}
range-not-supported = Сервер не поддерживает диапазоны байтов; используется один поток: {$url}
checksum-mismatch = Несовпадение контрольной суммы: ожидалось {$expected}, получено {$actual}
checksum-ok = Контрольная сумма проверена: {$file}
batch-started = Запуск пакета из {$count} файлов
batch-finished = Пакет завершён: успешно {$succeeded}, с ошибками {$failed} из {$total}
file-paused = Задача {$id} приостановлена
file-resumed = Задача {$id} возобновлена
concurrency-updated = Число одновременных загрузок установлено на {$max}
log-rotated = Журнал ротирован в {$file}
ssrf-blocked = Заблокирован адрес в частной сети: {$url}
path-traversal-blocked = Заблокирован небезопасный путь вывода: {$path}
resume-started = Возобновление загрузки: {$url}
