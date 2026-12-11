//! Server probing, segment planning and the token-bucket rate limiter.

use std::sync::Mutex;
use std::time::{Duration, Instant};

use reqwest::header::{
    ACCEPT_RANGES, CONTENT_DISPOSITION, CONTENT_LENGTH, CONTENT_RANGE, ETAG, LAST_MODIFIED,
};
use reqwest::StatusCode;

use crate::error::DownloadError;

/// Result of probing a server before a download starts.
#[derive(Debug, Clone)]
pub struct FileProbe {
    /// Validated URL actually probed.
    pub url: url::Url,
    /// `true` when the server supports byte ranges (HTTP 206 / `Accept-Ranges: bytes`).
    pub supports_range: bool,
    /// Total size in bytes, when the server declares it.
    pub total_size: Option<u64>,
    /// Strong validator for `If-Range` on resume.
    pub etag: Option<String>,
    /// Fallback validator for `If-Range` on resume.
    pub last_modified: Option<String>,
    /// File name suggested by `Content-Disposition`, when present.
    pub suggested_filename: Option<String>,
}

/// Probes the server: `HEAD` first, then a `GET` with `Range: bytes=0-0`
/// fallback for servers that ignore or reject `HEAD`.
pub async fn probe_file(
    client: &reqwest::Client,
    url: &url::Url,
) -> Result<FileProbe, DownloadError> {
    let mut probe = FileProbe {
        url: url.clone(),
        supports_range: false,
        total_size: None,
        etag: None,
        last_modified: None,
        suggested_filename: None,
    };

    if let Ok(resp) = client.head(url.clone()).send().await {
        if resp.status().is_success() {
            let headers = resp.headers();
            probe.total_size = headers
                .get(CONTENT_LENGTH)
                .and_then(|v| v.to_str().ok())
                .and_then(|v| v.parse().ok());
            probe.supports_range = headers
                .get(ACCEPT_RANGES)
                .and_then(|v| v.to_str().ok())
                .map(|v| v.split(',').any(|p| p.trim() == "bytes"))
                .unwrap_or(false);
            probe.etag = headers
                .get(ETAG)
                .and_then(|v| v.to_str().ok())
                .map(String::from);
            probe.last_modified = headers
                .get(LAST_MODIFIED)
                .and_then(|v| v.to_str().ok())
                .map(String::from);
            probe.suggested_filename = headers
                .get(CONTENT_DISPOSITION)
                .and_then(|v| v.to_str().ok())
                .and_then(parse_content_disposition);
            if probe.supports_range && probe.total_size.is_some() {
                return Ok(probe);
            }
        }
    }

    // Fallback: a 1-byte ranged GET tells us both range support and the
    // total size via `Content-Range: bytes 0-0/<total>`.
    let resp = client
        .get(url.clone())
        .header(reqwest::header::RANGE, "bytes=0-0")
        .send()
        .await?;
    let status = resp.status();
    let headers = resp.headers().clone();
    if status == StatusCode::PARTIAL_CONTENT {
        probe.supports_range = true;
        if let Some(cr) = headers.get(CONTENT_RANGE).and_then(|v| v.to_str().ok()) {
            if let Some(total) = parse_content_range_total(cr) {
                probe.total_size = Some(total);
            }
        }
    } else if status.is_success() {
        probe.supports_range = false;
        probe.total_size = headers
            .get(CONTENT_LENGTH)
            .and_then(|v| v.to_str().ok())
            .and_then(|v| v.parse().ok());
    } else {
        return Err(DownloadError::Http {
            status: status.as_u16(),
            url: url.to_string(),
        });
    }
    probe.etag = probe.etag.or_else(|| {
        headers
            .get(ETAG)
            .and_then(|v| v.to_str().ok())
            .map(String::from)
    });
    probe.last_modified = probe.last_modified.or_else(|| {
        headers
            .get(LAST_MODIFIED)
            .and_then(|v| v.to_str().ok())
            .map(String::from)
    });
    probe.suggested_filename = probe.suggested_filename.clone().or_else(|| {
        headers
            .get(CONTENT_DISPOSITION)
            .and_then(|v| v.to_str().ok())
            .and_then(parse_content_disposition)
    });
    // Drop the (at most 1-byte) body immediately.
    drop(resp);
    Ok(probe)
}

/// Parses `bytes 0-0/12345` into `12345`; `bytes 0-0/*` yields `None`.
pub fn parse_content_range_total(value: &str) -> Option<u64> {
    let total = value.rsplit('/').next()?;
    if total.trim() == "*" {
        return None;
    }
    total.trim().parse().ok()
}

/// Extracts the file name from a `Content-Disposition` header, supporting
/// both `filename="..."` and RFC 5987 `filename*=UTF-8''...` forms.
pub fn parse_content_disposition(value: &str) -> Option<String> {
    let lower = value.to_ascii_lowercase();
    if let Some(pos) = lower.find("filename*=") {
        let raw = value[pos + "filename*=".len()..].trim().trim_matches('"');
        let parts: Vec<&str> = raw.split('\'').collect();
        // RFC 5987: charset'lang'value — the value is the third part.
        let value_part = parts.get(2).copied().unwrap_or("");
        let decoded = percent_decode_str(value_part);
        if !decoded.is_empty() {
            return Some(decoded);
        }
    }
    let pos = lower.find("filename=")?;
    let raw = value[pos + "filename=".len()..].trim();
    let unquoted = raw.trim_matches('"');
    let name = unquoted
        .split(';')
        .next()
        .unwrap_or("")
        .trim()
        .trim_matches('"');
    if name.is_empty() {
        None
    } else {
        Some(name.to_string())
    }
}

/// Minimal percent-decoder for RFC 5987 ext-values.
pub fn percent_decode_str(s: &str) -> String {
    let bytes = s.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 < bytes.len() {
            let hex = bytes.get(i + 1..i + 3);
            if let Some(hex) = hex {
                if let Ok(v) = u8::from_str_radix(std::str::from_utf8(hex).unwrap_or(""), 16) {
                    out.push(v);
                    i += 3;
                    continue;
                }
            }
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// Splits `total_size` bytes into `k` contiguous inclusive ranges
/// `[start, end]`, distributing the remainder to the first segments.
pub fn plan_segments(total_size: u64, k: usize) -> Vec<(u64, u64)> {
    let k = k.max(1);
    if total_size == 0 {
        return vec![(0, 0)];
    }
    let k = k.min(total_size as usize);
    let base = total_size / k as u64;
    let rem = total_size % k as u64;
    let mut out = Vec::with_capacity(k);
    let mut start = 0u64;
    for i in 0..k as u64 {
        let len = base + u64::from(i < rem);
        let end = start + len - 1;
        out.push((start, end));
        start = end + 1;
    }
    out
}

/// Smallest byte range worth stealing in the work-stealing scheduler.
pub const MIN_STEAL_BYTES: u64 = 256 * 1024;

/// Internal byte-range work-stealing table shared by segment workers.
#[derive(Debug)]
pub struct SharedSegments {
    /// Current state of every segment (mutable, grows when workers steal).
    pub segs: Mutex<Vec<crate::metadata::SegmentState>>,
    /// Set when any worker records a fatal error; the others stop early.
    pub aborted: std::sync::atomic::AtomicBool,
    /// First fatal error observed.
    pub first_error: Mutex<Option<DownloadError>>,
}

impl SharedSegments {
    pub fn new(initial: Vec<crate::metadata::SegmentState>) -> Self {
        Self {
            segs: Mutex::new(initial),
            aborted: std::sync::atomic::AtomicBool::new(false),
            first_error: Mutex::new(None),
        }
    }

    /// Records the first fatal error and signals all workers to abort.
    pub fn record_error(&self, err: DownloadError) {
        if let Ok(mut guard) = self.first_error.lock() {
            if guard.is_none() {
                *guard = Some(err);
            }
        }
        self.aborted
            .store(true, std::sync::atomic::Ordering::SeqCst);
    }

    /// Snapshot for metadata persistence.
    pub fn snapshot(&self) -> Vec<crate::metadata::SegmentState> {
        self.segs.lock().map(|s| s.clone()).unwrap_or_default()
    }
}

/// Token-bucket rate limiter in bytes per second, smooth enough for small
/// HTTP chunks (burst capacity equals one second of bandwidth).
pub struct TokenBucket {
    rate_bps: u64,
    capacity: f64,
    state: Mutex<TokenState>,
}

#[derive(Debug)]
struct TokenState {
    tokens: f64,
    last: Instant,
}

impl TokenBucket {
    /// Creates a bucket allowing `rate_bps` bytes per second on average.
    pub fn new(rate_bps: u64) -> Self {
        let rate = rate_bps.max(1);
        Self {
            rate_bps: rate,
            capacity: rate as f64,
            state: Mutex::new(TokenState {
                tokens: rate as f64,
                last: Instant::now(),
            }),
        }
    }

    /// Bytes per second configured for this bucket.
    pub fn rate_bps(&self) -> u64 {
        self.rate_bps
    }

    /// Acquires `n` bytes of budget, asynchronously sleeping until available.
    pub async fn acquire(&self, n: u64) {
        let n = n.max(1) as f64;
        loop {
            let wait_secs = {
                let mut st = self.state.lock().unwrap_or_else(|e| e.into_inner());
                let now = Instant::now();
                let elapsed = now.duration_since(st.last).as_secs_f64();
                st.last = now;
                st.tokens = (st.tokens + elapsed * self.rate_bps as f64).min(self.capacity);
                if st.tokens >= n {
                    st.tokens -= n;
                    0.0
                } else {
                    (n - st.tokens) / self.rate_bps as f64
                }
            };
            if wait_secs <= 0.0 {
                return;
            }
            tokio::time::sleep(Duration::from_secs_f64(wait_secs)).await;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;

    #[test]
    fn content_range_total_parsing() {
        assert_eq!(parse_content_range_total("bytes 0-0/12345"), Some(12345));
        assert_eq!(parse_content_range_total("bytes 0-99/*"), None);
        assert_eq!(parse_content_range_total("garbage"), None);
    }

    #[test]
    fn content_disposition_parsing() {
        assert_eq!(
            parse_content_disposition("attachment; filename=\"archive.tar.gz\""),
            Some("archive.tar.gz".to_string())
        );
        assert_eq!(
            parse_content_disposition("attachment; filename=plain.bin"),
            Some("plain.bin".to_string())
        );
        assert_eq!(
            parse_content_disposition("attachment; filename*=UTF-8''na%C3%AFve%20file.zip"),
            Some("naïve file.zip".to_string())
        );
        assert_eq!(parse_content_disposition("inline"), None);
    }

    #[test]
    fn segment_planning_covers_every_byte() {
        assert_eq!(plan_segments(10, 3), vec![(0, 3), (4, 6), (7, 9)]);
        assert_eq!(plan_segments(4, 8), vec![(0, 0), (1, 1), (2, 2), (3, 3)]);
        assert_eq!(plan_segments(0, 4), vec![(0, 0)]);
        assert_eq!(plan_segments(1, 4), vec![(0, 0)]);
        for (total, k) in [(1_048_576u64, 4u64), (999_999, 7), (1024, 32), (123, 5)] {
            let segs = plan_segments(total, k as usize);
            assert_eq!(segs.len() as u64, k.min(total));
            let mut covered = 0u64;
            let mut prev_end: Option<u64> = None;
            for (s, e) in &segs {
                if let Some(pe) = prev_end {
                    assert_eq!(*s, pe + 1, "segments must be contiguous");
                }
                assert!(e >= s);
                covered += e - s + 1;
                prev_end = Some(*e);
            }
            assert_eq!(covered, total);
        }
    }

    #[tokio::test]
    async fn token_bucket_throttles_to_rate() {
        // 400 KB/s: acquiring 400 KB twice must take ~1s wall time.
        let bucket = Arc::new(TokenBucket::new(400 * 1024));
        let start = Instant::now();
        bucket.acquire(400 * 1024).await;
        bucket.acquire(400 * 1024).await;
        let elapsed = start.elapsed();
        assert!(
            elapsed >= Duration::from_millis(700),
            "expected noticeable throttling, got {elapsed:?}"
        );
    }
}
