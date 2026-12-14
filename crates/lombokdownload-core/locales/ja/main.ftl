# LombokDownload — ja
# Core engine / CLI user-facing messages (Project Fluent).

download-start = ダウンロードを開始: {$url}
download-complete = ダウンロード完了: {$url}（{$bytes} バイト）
download-failed = ダウンロード失敗: {$url} — {$error}
retry-attempt = 再試行中（{$max} 回中 {$attempt} 回目）: {$error}
server-file-changed = サーバー上のファイルが変更されました。最初からやり直します: {$url}
range-not-supported = サーバーはバイト範囲に対応していないため、単一ストリームを使用します: {$url}
checksum-mismatch = チェックサム不一致: 期待値 {$expected}、実際 {$actual}
checksum-ok = チェックサム検証済み: {$file}
batch-started = {$count} 件のバッチを開始
batch-finished = バッチ完了: 全 {$total} 件中 {$succeeded} 件成功、{$failed} 件失敗
file-paused = タスク {$id} を一時停止
file-resumed = タスク {$id} を再開
concurrency-updated = 同時ダウンロード数を {$max} に設定
log-rotated = ログをローテーション: {$file}
ssrf-blocked = プライベートネットワークの宛先をブロック: {$url}
path-traversal-blocked = 安全でない出力パスをブロック: {$path}
resume-started = ダウンロードを再開: {$url}
