# LombokDownload — zh-Hans
# Core engine / CLI user-facing messages (Project Fluent).

download-start = 开始下载：{$url}
download-complete = 下载完成：{$url}（{$bytes} 字节）
download-failed = 下载失败：{$url} — {$error}
retry-attempt = 正在重试（第 {$attempt} 次，共 {$max} 次）：{$error}
server-file-changed = 服务器上的文件已变更；从头重新开始：{$url}
range-not-supported = 服务器不支持字节范围请求；改用单一流下载：{$url}
checksum-mismatch = 校验和不匹配：期望 {$expected}，实际 {$actual}
checksum-ok = 校验和已验证：{$file}
batch-started = 开始批量下载，共 {$count} 个文件
batch-finished = 批量下载完成：{$total} 个中 {$succeeded} 个成功，{$failed} 个失败
file-paused = 任务 {$id} 已暂停
file-resumed = 任务 {$id} 已恢复
concurrency-updated = 并发下载数已设置为 {$max}
log-rotated = 日志已轮转到 {$file}
ssrf-blocked = 已拦截私有网络目标：{$url}
path-traversal-blocked = 已拦截不安全的输出路径：{$path}
resume-started = 恢复下载：{$url}
