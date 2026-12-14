# LombokDownload — ar
# Core engine / CLI user-facing messages (Project Fluent).
# Text direction: RTL (see crates/lombokdownload-core/src/i18n.rs text_direction).

download-start = بدء التنزيل: {$url}
download-complete = اكتمل التنزيل: {$url} ({$bytes} بايت)
download-failed = فشل التنزيل: {$url} — {$error}
retry-attempt = إعادة المحاولة (المحاولة {$attempt} من {$max}): {$error}
server-file-changed = تغيّر الملف على الخادم؛ إعادة البدء من الصفر: {$url}
range-not-supported = الخادم لا يدعم نطاقات البايت؛ استخدام تدفق واحد: {$url}
checksum-mismatch = عدم تطابق المجموع الاختباري: المتوقع {$expected}، الفعلي {$actual}
checksum-ok = تم التحقق من المجموع الاختباري: {$file}
batch-started = بدء دفعة من {$count} ملفات
batch-finished = انتهت الدفعة: نجح {$succeeded}، فشل {$failed} من إجمالي {$total}
file-paused = تم إيقاف المهمة {$id} مؤقتاً
file-resumed = تم استئناف المهمة {$id}
concurrency-updated = تم تعيين التنزيلات المتزامنة على {$max}
log-rotated = تم تدوير السجل إلى {$file}
ssrf-blocked = تم حظر هدف في الشبكة الخاصة: {$url}
path-traversal-blocked = تم حظر مسار إخراج غير آمن: {$path}
resume-started = استئناف التنزيل: {$url}
