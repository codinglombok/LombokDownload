# LombokDownload — hi
# Core engine / CLI user-facing messages (Project Fluent).

download-start = डाउनलोड शुरू: {$url}
download-complete = डाउनलोड पूर्ण: {$url} ({$bytes} बाइट)
download-failed = डाउनलोड विफल: {$url} — {$error}
retry-attempt = पुनः प्रयास (प्रयास {$attempt}/{$max}): {$error}
server-file-changed = सर्वर पर फ़ाइल बदल गई; शुरू से पुनः आरंभ: {$url}
range-not-supported = सर्वर बाइट रेंज का समर्थन नहीं करता; एकल स्ट्रीम का उपयोग: {$url}
checksum-mismatch = चेकसम मेल नहीं खाता: अपेक्षित {$expected}, प्राप्त {$actual}
checksum-ok = चेकसम सत्यापित: {$file}
batch-started = {$count} फ़ाइलों का बैच शुरू
batch-finished = बैच समाप्त: {$total} में से {$succeeded} सफल, {$failed} विफल
file-paused = कार्य {$id} रुका हुआ
file-resumed = कार्य {$id} पुनः आरंभ
concurrency-updated = समानांतर डाउनलोड {$max} पर सेट
log-rotated = लॉग रोटेट हुआ: {$file}
ssrf-blocked = निजी नेटवर्क लक्ष्य अवरुद्ध: {$url}
path-traversal-blocked = असुरक्षित आउटपुट पथ अवरुद्ध: {$path}
resume-started = डाउनलोड पुनः आरंभ: {$url}
