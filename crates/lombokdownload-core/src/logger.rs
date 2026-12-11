//! Rotating UTF-8 text logger for download activity.
//!
//! Every download event is appended as one line:
//! `[TIMESTAMP_UTC] | STATUS | HTTP_CODE | BYTES | AVG_SPEED | FILENAME | URL | ERROR_MSG`
//!
//! Rotation triggers when **either** `max_entries` or `max_bytes` is reached.
//! Before opening the next file the logger `flush()`es, calls `sync_all()`,
//! and **explicitly drops** the old file handle first — the critical detail
//! that avoids Windows file-locking errors (`os error 32`) and guarantees no
//! log line is ever lost across the rotation.

use std::fs::{File, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use crate::config::LogRotationConfig;
use crate::error::DownloadError;
use crate::timefmt;

/// One structured log record.
#[derive(Debug, Clone)]
pub struct LogEntry<'a> {
    /// e.g. `SUCCESS`, `FAILED`, `RESUMED`, `RESTARTED`, `RETRY`, `INFO`.
    pub status: &'a str,
    /// HTTP status of the final response, or `0` when not applicable.
    pub http_code: u16,
    /// Bytes transferred for the event.
    pub bytes: u64,
    /// Average speed in bytes/s for the event, when known.
    pub avg_speed_bps: Option<f64>,
    /// Sanitized output file name.
    pub filename: &'a str,
    /// Source URL.
    pub url: &'a str,
    /// Error message, if any.
    pub error: Option<&'a str>,
}

struct LoggerInner {
    writer: Option<File>,
    path: Option<PathBuf>,
    seq: u32,
    entries: usize,
    bytes: u64,
}

/// Thread-safe rolling `.txt` logger.
pub struct RotatingLogger {
    dir: PathBuf,
    base: String,
    cfg: LogRotationConfig,
    inner: Mutex<LoggerInner>,
}

impl RotatingLogger {
    /// Creates a logger writing `{base}_{YYYYMMDD}_{NNN}.txt` files into
    /// `dir` (created on demand). The configuration is validated first.
    pub fn new(dir: &Path, base: &str, cfg: LogRotationConfig) -> Result<Self, DownloadError> {
        cfg.validate()?;
        std::fs::create_dir_all(dir)?;
        Ok(Self {
            dir: dir.to_path_buf(),
            base: base.to_string(),
            cfg,
            inner: Mutex::new(LoggerInner {
                writer: None,
                path: None,
                seq: 0,
                entries: 0,
                bytes: 0,
            }),
        })
    }

    /// Formats one entry into the standardized single line.
    pub fn format_entry(entry: &LogEntry<'_>) -> String {
        let ts = timefmt::now_utc();
        let http = if entry.http_code == 0 {
            "-".to_string()
        } else {
            entry.http_code.to_string()
        };
        let speed = fmt_speed(entry.avg_speed_bps);
        let error = entry
            .error
            .map(sanitize_field)
            .unwrap_or_else(|| "-".into());
        format!(
            "[{ts}] | {} | {http} | {} | {speed} | {} | {} | {error}",
            sanitize_field(entry.status),
            entry.bytes,
            sanitize_field(entry.filename),
            sanitize_field(entry.url),
        )
    }

    /// Appends one entry, rotating the file when a threshold is hit.
    pub fn log(&self, entry: &LogEntry<'_>) -> Result<(), DownloadError> {
        let line = Self::format_entry(entry);
        let mut inner = self.inner.lock().map_err(|_| poisoned())?;
        if inner.writer.is_none() {
            Self::open_next(&self.dir, &self.base, &mut inner)?;
        }
        let line_len = line.len() as u64 + 1;

        // Byte-threshold pre-check: rotate *before* writing so a file never
        // exceeds its budget (unless a single line alone exceeds it).
        if let Some(max_bytes) = self.cfg.max_bytes {
            if inner.bytes > 0 && inner.bytes + line_len > max_bytes {
                Self::rotate_locked(&self.dir, &self.base, &mut inner)?;
            }
        }

        let writer = inner
            .writer
            .as_mut()
            .ok_or_else(|| DownloadError::LogRotationError("log writer not open".into()))?;
        writer.write_all(line.as_bytes())?;
        writer.write_all(b"\n")?;
        writer.flush()?;
        inner.bytes += line_len;
        inner.entries += 1;

        // Entry-count threshold: rotate *after* the write so exactly
        // `max_entries` lines land in each file.
        if let Some(max_entries) = self.cfg.max_entries {
            if inner.entries >= max_entries {
                Self::rotate_locked(&self.dir, &self.base, &mut inner)?;
            }
        }
        Ok(())
    }

    /// Explicitly rotates: flush + sync_all + drop the old handle, then open
    /// the next sequence number.
    pub fn rotate(&self) -> Result<(), DownloadError> {
        let mut inner = self.inner.lock().map_err(|_| poisoned())?;
        Self::rotate_locked(&self.dir, &self.base, &mut inner)
    }

    /// Flushes, syncs and closes the current handle (idempotent).
    pub fn close(&self) -> Result<(), DownloadError> {
        let mut inner = self.inner.lock().map_err(|_| poisoned())?;
        if let Some(mut writer) = inner.writer.take() {
            writer.flush()?;
            writer.sync_all()?;
        } // writer dropped here — old handle is closed before any new open
        inner.entries = 0;
        inner.bytes = 0;
        Ok(())
    }

    /// Path of the file currently being written (after the first entry).
    pub fn current_file(&self) -> Option<PathBuf> {
        self.inner.lock().ok().and_then(|i| i.path.clone())
    }

    /// Current sequence number (`1` = `_001.txt`).
    pub fn sequence(&self) -> u32 {
        self.inner.lock().map(|i| i.seq).unwrap_or(0)
    }

    fn rotate_locked(dir: &Path, base: &str, inner: &mut LoggerInner) -> Result<(), DownloadError> {
        if let Some(mut writer) = inner.writer.take() {
            writer.flush()?;
            writer.sync_all()?;
        } // explicit drop: old handle fully closed before the new open
        inner.entries = 0;
        inner.bytes = 0;
        Self::open_next(dir, base, inner)
    }

    fn open_next(dir: &Path, base: &str, inner: &mut LoggerInner) -> Result<(), DownloadError> {
        inner.seq = next_sequence(dir, base);
        let date = timefmt::now_utc_date();
        let path = dir.join(format!("{base}_{date}_{:03}.txt", inner.seq));
        let file = OpenOptions::new()
            .create(true)
            .append(true)
            .open(&path)
            .map_err(|e| {
                DownloadError::LogRotationError(format!("cannot open {}: {e}", path.display()))
            })?;
        inner.writer = Some(file);
        inner.path = Some(path);
        Ok(())
    }
}

fn poisoned() -> DownloadError {
    DownloadError::LogRotationError("logger mutex poisoned".into())
}

/// Finds the next free sequence number by scanning existing files
/// (`{base}_*_{NNN}.txt`), so restarts never overwrite old logs.
fn next_sequence(dir: &Path, base: &str) -> u32 {
    let prefix = format!("{base}_");
    let mut max_seq = 0u32;
    if let Ok(entries) = std::fs::read_dir(dir) {
        for e in entries.flatten() {
            let name = e.file_name();
            let name = name.to_string_lossy();
            if let Some(rest) = name
                .strip_prefix(&prefix)
                .and_then(|r| r.strip_suffix(".txt"))
            {
                if let Some(seq_str) = rest.rsplit('_').next() {
                    if let Ok(seq) = seq_str.parse::<u32>() {
                        max_seq = max_seq.max(seq);
                    }
                }
            }
        }
    }
    max_seq + 1
}

/// Replaces characters that would break the pipe-delimited line format.
fn sanitize_field(s: &str) -> String {
    s.chars()
        .map(|c| match c {
            '|' => '/',
            '\n' | '\r' | '\t' | '\0' => ' ',
            c => c,
        })
        .collect()
}

/// Human-readable speed (`2.50 MB/s`), or `-` when unknown.
pub fn fmt_speed(bps: Option<f64>) -> String {
    let Some(bps) = bps else { return "-".into() };
    if !bps.is_finite() || bps <= 0.0 {
        return "-".into();
    }
    const KB: f64 = 1024.0;
    const MB: f64 = KB * 1024.0;
    const GB: f64 = MB * 1024.0;
    if bps >= GB {
        format!("{:.2} GB/s", bps / GB)
    } else if bps >= MB {
        format!("{:.2} MB/s", bps / MB)
    } else if bps >= KB {
        format!("{:.2} KB/s", bps / KB)
    } else {
        format!("{:.0} B/s", bps)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;
    use std::sync::Arc;

    fn entry(status: &'static str) -> LogEntry<'static> {
        LogEntry {
            status,
            http_code: 200,
            bytes: 1024,
            avg_speed_bps: Some(2.5 * 1024.0 * 1024.0),
            filename: "file.zip",
            url: "https://example.com/file.zip",
            error: None,
        }
    }

    fn count_lines(path: &Path) -> usize {
        std::fs::read_to_string(path).unwrap().lines().count()
    }

    #[test]
    fn entry_count_rotation_produces_exact_file_sizes() {
        let dir = std::env::temp_dir().join(format!("ld-log-entries-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let cfg = LogRotationConfig {
            max_entries: Some(10),
            max_bytes: None,
        };
        let logger = RotatingLogger::new(&dir, "lombokdownload", cfg).unwrap();
        for _ in 0..25 {
            logger.log(&entry("SUCCESS")).unwrap();
        }
        let mut files: Vec<PathBuf> = std::fs::read_dir(&dir)
            .unwrap()
            .flatten()
            .map(|e| e.path())
            .filter(|p| p.extension().is_some_and(|e| e == "txt"))
            .collect();
        files.sort();
        assert_eq!(files.len(), 3, "expected exactly 3 rotated files");
        assert_eq!(count_lines(&files[0]), 10);
        assert_eq!(count_lines(&files[1]), 10);
        assert_eq!(count_lines(&files[2]), 5);
        // No data lost: 25 lines total, no lingering file handles needed.
        assert!(logger.current_file().is_some());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn byte_size_rotation_never_exceeds_budget() {
        let dir = std::env::temp_dir().join(format!("ld-log-bytes-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let cfg = LogRotationConfig {
            max_entries: None,
            max_bytes: Some(600),
        };
        let logger = RotatingLogger::new(&dir, "lombokdownload", cfg).unwrap();
        for _ in 0..40 {
            logger.log(&entry("SUCCESS")).unwrap();
        }
        logger.close().unwrap();
        let mut files: Vec<PathBuf> = std::fs::read_dir(&dir)
            .unwrap()
            .flatten()
            .map(|e| e.path())
            .filter(|p| p.extension().is_some_and(|e| e == "txt"))
            .collect();
        files.sort();
        assert!(files.len() > 1, "byte threshold must trigger rotation");
        for f in &files {
            let len = std::fs::metadata(f).unwrap().len();
            // Every file except possibly a lone oversize line stays within budget.
            assert!(len <= 600 || std::fs::read_to_string(f).unwrap().lines().count() == 1);
        }
        let total: usize = files.iter().map(|f| count_lines(f)).sum();
        assert_eq!(total, 40, "no log line may be lost during rotation");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn concurrent_writers_never_lose_lines() {
        let dir = std::env::temp_dir().join(format!("ld-log-conc-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let cfg = LogRotationConfig {
            max_entries: Some(100),
            max_bytes: None,
        };
        let logger = Arc::new(RotatingLogger::new(&dir, "lombokdownload", cfg).unwrap());
        let handles: Vec<_> = (0..8)
            .map(|_| {
                let l = logger.clone();
                std::thread::spawn(move || {
                    for _ in 0..50 {
                        l.log(&entry("SUCCESS")).unwrap();
                    }
                })
            })
            .collect();
        for h in handles {
            h.join().unwrap();
        }
        logger.close().unwrap();
        let files: Vec<PathBuf> = std::fs::read_dir(&dir)
            .unwrap()
            .flatten()
            .map(|e| e.path())
            .filter(|p| p.extension().is_some_and(|e| e == "txt"))
            .collect();
        let total: usize = files.iter().map(|f| count_lines(f)).sum();
        assert_eq!(total, 400, "8 threads x 50 entries must produce 400 lines");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn line_format_has_eight_fields() {
        let line = RotatingLogger::format_entry(&entry("SUCCESS"));
        let fields: Vec<&str> = line.split(" | ").collect();
        assert_eq!(fields.len(), 8);
        assert!(fields[0].starts_with('[') && fields[0].ends_with("Z]"));
        assert_eq!(fields[1], "SUCCESS");
        assert_eq!(fields[3], "1024");
        assert!(fields[4].ends_with("MB/s"));
        // Pipe characters inside user data are neutralized.
        let weird = LogEntry {
            status: "FAILED",
            http_code: 0,
            bytes: 0,
            avg_speed_bps: None,
            filename: "a|b\nc",
            url: "https://x/y|z",
            error: Some("boom | boom\n"),
        };
        let line = RotatingLogger::format_entry(&weird);
        assert_eq!(line.split(" | ").count(), 8);
        assert!(!line.contains('\n'));
    }

    #[test]
    fn restart_does_not_overwrite_previous_logs() {
        let dir = std::env::temp_dir().join(format!("ld-log-restart-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let cfg = LogRotationConfig::default();
        {
            let l1 = RotatingLogger::new(&dir, "lombokdownload", cfg.clone()).unwrap();
            l1.log(&entry("SUCCESS")).unwrap();
            l1.close().unwrap();
        }
        {
            let l2 = RotatingLogger::new(&dir, "lombokdownload", cfg).unwrap();
            l2.log(&entry("SUCCESS")).unwrap();
            assert_eq!(l2.sequence(), 2, "second instance must continue at _002");
        }
        let files = std::fs::read_dir(&dir).unwrap().count();
        assert_eq!(files, 2);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn speed_formatting() {
        let mut m = HashMap::new();
        m.insert(fmt_speed(None), "-");
        m.insert(fmt_speed(Some(0.0)), "-");
        m.insert(fmt_speed(Some(512.0)), "512 B/s");
        m.insert(fmt_speed(Some(1024.0)), "1.00 KB/s");
        m.insert(fmt_speed(Some(1024.0 * 1024.0)), "1.00 MB/s");
        for (got, want) in m {
            assert_eq!(got, want);
        }
    }
}
