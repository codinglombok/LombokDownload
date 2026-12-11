//! Error types for the LombokDownload core engine.

use thiserror::Error;

/// All errors produced by the download engine.
#[derive(Debug, Error)]
pub enum DownloadError {
    /// Underlying transport or protocol failure from the HTTP client.
    #[error("network error: {0}")]
    Network(#[from] reqwest::Error),

    /// Local filesystem failure.
    #[error("io error: {0}")]
    Io(#[from] std::io::Error),

    /// The server answered with an unexpected HTTP status code.
    #[error("unexpected HTTP status {status} for {url}")]
    Http { status: u16, url: String },

    /// The server does not support HTTP `Range` requests, so multi-segment
    /// downloading and byte-resume are impossible for this file.
    #[error("server does not support HTTP range requests")]
    RangeNotSupported,

    /// The file on the server changed since the download was interrupted
    /// (validated through `If-Range` / ETag / Last-Modified).
    #[error("server file changed since the download started; a safe restart is required")]
    ServerFileChanged,

    /// The downloaded file's SHA-256 digest does not match the expected value.
    #[error("checksum mismatch: expected {expected}, got {actual}")]
    ChecksumMismatch { expected: String, actual: String },

    /// A filename tried to escape the download directory.
    #[error("path traversal attempt detected: {0}")]
    PathTraversalAttempt(String),

    /// A URL targets a private / loopback network while
    /// `allow_private_network = false`.
    #[error("SSRF attempt blocked: {0}")]
    SsrfBlocked(String),

    /// A batch file contains an invalid entry.
    #[error("batch parse error at line {line}: {message}")]
    BatchParseError { line: usize, message: String },

    /// The rotating logger failed to rotate its output file.
    #[error("log rotation error: {0}")]
    LogRotationError(String),

    /// A configuration value is outside its safe range.
    #[error("invalid configuration: {0}")]
    InvalidConfig(String),

    /// Malformed JSON (metadata files).
    #[error("json error: {0}")]
    Json(#[from] serde_json::Error),

    /// The URL could not be parsed or was rejected by validation.
    #[error("invalid url: {0}")]
    InvalidUrl(String),

    /// The download was aborted because another segment hit a fatal error.
    #[error("download aborted: {0}")]
    Aborted(String),

    /// The task referenced in a control call does not exist.
    #[error("unknown task id {0}")]
    UnknownTask(u64),
}

impl DownloadError {
    /// Returns `true` for error classes that are worth retrying with
    /// exponential backoff (transient network failures and server overload).
    pub fn is_retryable(&self) -> bool {
        match self {
            DownloadError::Network(_) => true,
            DownloadError::Http { status, .. } => *status == 429 || *status == 503,
            _ => false,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn retryable_classes() {
        let http = DownloadError::Http {
            status: 503,
            url: "u".into(),
        };
        assert!(http.is_retryable());
        let http429 = DownloadError::Http {
            status: 429,
            url: "u".into(),
        };
        assert!(http429.is_retryable());
        let http500 = DownloadError::Http {
            status: 500,
            url: "u".into(),
        };
        assert!(!http500.is_retryable());
        assert!(!DownloadError::RangeNotSupported.is_retryable());
        assert!(!DownloadError::SsrfBlocked("x".into()).is_retryable());
        let abort = DownloadError::Aborted("other segment failed".into());
        assert!(!abort.is_retryable());
    }
}
