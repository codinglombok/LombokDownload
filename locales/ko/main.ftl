# LombokDownload — ko
# Core engine / CLI user-facing messages (Project Fluent).

download-start = 다운로드 시작: {$url}
download-complete = 다운로드 완료: {$url} ({$bytes}바이트)
download-failed = 다운로드 실패: {$url} — {$error}
retry-attempt = 재시도 ({$max}회 중 {$attempt}회): {$error}
server-file-changed = 서버의 파일이 변경되었습니다. 처음부터 다시 시작: {$url}
range-not-supported = 서버가 바이트 범위를 지원하지 않아 단일 스트림 사용: {$url}
checksum-mismatch = 체크섬 불일치: 예상 {$expected}, 실제 {$actual}
checksum-ok = 체크섬 검증됨: {$file}
batch-started = {$count}개 파일 배치 시작
batch-finished = 배치 완료: 전체 {$total}개 중 {$succeeded}개 성공, {$failed}개 실패
file-paused = 작업 {$id} 일시 중지
file-resumed = 작업 {$id} 재개
concurrency-updated = 동시 다운로드 수가 {$max}(으)로 설정됨
log-rotated = 로그가 {$file}(으)로 로테이션됨
ssrf-blocked = 사설 네트워크 대상 차단됨: {$url}
path-traversal-blocked = 안전하지 않은 출력 경로 차단됨: {$path}
resume-started = 다운로드 재개: {$url}
