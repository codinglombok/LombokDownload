//! Crash-safe resume metadata (`.ldmeta`).
//!
//! State is saved with the **atomic write-then-rename** pattern: the JSON is
//! written to `<file>.ldmeta.tmp`, `sync_all()`ed, and then `rename()`d onto
//! `<file>.ldmeta`. A power loss or `kill -9` therefore never leaves a
//! half-written state file: readers either see the previous complete state
//! or the new complete state.

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};

use crate::error::DownloadError;
use crate::timefmt;

/// Current `.ldmeta` format version.
pub const META_FORMAT_VERSION: u32 = 1;

/// How long [`DownloadMetadata::remove_files`] keeps retrying a delete that
/// fails with a sharing violation. Windows real-time AV scanners can hold a
/// just-closed file open for seconds on slow CI runners; a missing file (the
/// common case) never waits at all.
const REMOVE_RETRY_BUDGET: Duration = Duration::from_secs(5);

/// Saved state of one byte range segment.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct SegmentState {
    /// Segment index (0-based, unique within one download).
    pub index: usize,
    /// First byte of the segment (inclusive), absolute file offset.
    pub start: u64,
    /// Next byte to fetch; all bytes `< current` are already on disk.
    pub current: u64,
    /// Last byte of the segment (inclusive). `u64::MAX` = open-ended
    /// (server did not declare a total size).
    pub end: u64,
    /// `true` when this segment has fully landed on disk.
    pub completed: bool,
}

impl SegmentState {
    /// Bytes of this segment still missing (`None` for open-ended segments).
    pub fn remaining(&self) -> Option<u64> {
        if self.end == u64::MAX {
            // Open-ended segment: total unknown by definition.
            return None;
        }
        if self.completed {
            Some(0)
        } else {
            Some(self.end - self.current + 1)
        }
    }
}

/// Full download state persisted next to the output file as
/// `<output>.ldmeta`.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct DownloadMetadata {
    /// Format version (`1`).
    pub version: u32,
    /// Source URL.
    pub url: String,
    /// `ETag` observed at download start (resume validation via `If-Range`).
    pub etag: Option<String>,
    /// `Last-Modified` observed at download start (fallback validator).
    pub last_modified: Option<String>,
    /// Total file size in bytes (`None` when the server did not declare it).
    pub total_size: Option<u64>,
    /// Absolute path of the output file this state belongs to.
    pub output_path: PathBuf,
    /// Optional expected SHA-256 of the complete file.
    pub sha256: Option<String>,
    /// Per-segment state vector.
    pub segments: Vec<SegmentState>,
    /// Whether the download used HTTP `Range` requests.
    pub used_range: bool,
    /// UTC timestamps for diagnostics.
    pub created_at: String,
    pub updated_at: String,
}

impl DownloadMetadata {
    /// `<output>` + `.ldmeta`.
    pub fn meta_path_for(output_path: &Path) -> PathBuf {
        let mut s = output_path.as_os_str().to_os_string();
        s.push(".ldmeta");
        PathBuf::from(s)
    }

    /// `<output>` + `.ldmeta.tmp` (intermediate file of the atomic rename).
    pub fn tmp_path_for(output_path: &Path) -> PathBuf {
        let mut s = output_path.as_os_str().to_os_string();
        s.push(".ldmeta.tmp");
        PathBuf::from(s)
    }

    /// Builds a fresh metadata object for a new download.
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        url: String,
        output_path: PathBuf,
        etag: Option<String>,
        last_modified: Option<String>,
        total_size: Option<u64>,
        sha256: Option<String>,
        segments: Vec<SegmentState>,
        used_range: bool,
    ) -> Self {
        let now = timefmt::now_utc();
        Self {
            version: META_FORMAT_VERSION,
            url,
            etag,
            last_modified,
            total_size,
            output_path,
            sha256,
            segments,
            used_range,
            created_at: now.clone(),
            updated_at: now,
        }
    }

    /// Atomically persists the state (write tmp → `sync_all()` → rename).
    pub fn save(&self, meta_path: &Path) -> Result<(), DownloadError> {
        let tmp_path = DownloadMetadata::tmp_path_for(meta_path);
        let json = serde_json::to_vec_pretty(self)?;
        {
            use std::io::Write;
            let mut f = std::fs::File::create(&tmp_path)?;
            f.write_all(&json)?;
            f.sync_all()?;
        } // tmp file handle closed before the rename
          // `std::fs::rename` replaces an existing destination on every
          // platform (Windows uses MoveFileExW with MOVEFILE_REPLACE_EXISTING),
          // so there is no remove-then-rename gap and the state file is never
          // momentarily absent. Real-time antivirus scanners on Windows briefly
          // hold just-closed files open, which can make the rename fail
          // transiently with a sharing violation (os error 5/32); retry with a
          // short backoff before surfacing the error.
        let mut delay = Duration::from_millis(10);
        loop {
            match std::fs::rename(&tmp_path, meta_path) {
                Ok(()) => break,
                Err(_) if delay < Duration::from_millis(320) => {
                    std::thread::sleep(delay);
                    delay *= 2;
                }
                Err(err) => return Err(err.into()),
            }
        }
        // Best-effort directory sync so the rename itself is durable.
        if let Some(parent) = meta_path.parent() {
            if let Ok(dir) = std::fs::File::open(parent) {
                let _ = dir.sync_all();
            }
        }
        Ok(())
    }

    /// Loads and parses a `.ldmeta` file.
    pub fn load(meta_path: &Path) -> Result<Self, DownloadError> {
        let raw = std::fs::read_to_string(meta_path)?;
        let meta: Self = serde_json::from_str(&raw)?;
        Ok(meta)
    }

    /// Removes the state file and any leftover tmp file (ignore missing).
    pub fn remove_files(output_path: &Path) {
        // Real-time antivirus scanners on Windows briefly hold just-closed
        // files open, so a delete right after the final atomic save can fail
        // transiently with a sharing violation (os error 5/32) — the same
        // window `save()` retries for. Without a retry the stale `.ldmeta`
        // survives a *completed* download, so the file still looks resumable
        // and windows-latest CI observed exactly that flake (`meta must be
        // removed after success`). A missing file (the common case) is gone
        // on attempt one; a stubborn sharing violation is retried with a
        // short backoff for up to [`REMOVE_RETRY_BUDGET`], after which the
        // removal stays best-effort so the completion path keeps moving.
        for path in [
            DownloadMetadata::meta_path_for(output_path),
            DownloadMetadata::tmp_path_for(output_path),
        ] {
            let deadline = Instant::now() + REMOVE_RETRY_BUDGET;
            let mut delay = Duration::from_millis(10);
            loop {
                match std::fs::remove_file(&path) {
                    Ok(()) => break,
                    Err(err) if err.kind() == std::io::ErrorKind::NotFound => break,
                    Err(_) if Instant::now() < deadline => {
                        std::thread::sleep(delay);
                        delay = (delay * 2).min(Duration::from_millis(250));
                    }
                    Err(_) => break,
                }
            }
        }
    }

    /// `true` when every segment is marked completed.
    pub fn is_complete(&self) -> bool {
        self.segments.iter().all(|s| s.completed)
    }

    /// Total bytes still to fetch (`None` when the size is open-ended).
    pub fn remaining_bytes(&self) -> Option<u64> {
        let mut sum = 0u64;
        for s in &self.segments {
            sum += s.remaining()?;
        }
        Some(sum)
    }

    /// Convenience snapshot for the periodic saver: same state, fresh
    /// `updated_at`.
    pub fn with_fresh_timestamp(&self) -> Self {
        let mut clone = self.clone();
        clone.updated_at = timefmt::now_utc();
        clone
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample() -> DownloadMetadata {
        DownloadMetadata::new(
            "https://example.com/file.iso".into(),
            PathBuf::from("/tmp/ld/file.iso"),
            Some("\"etag-1\"".into()),
            Some("Tue, 01 Jan 2026 00:00:00 GMT".into()),
            Some(1000),
            None,
            vec![
                SegmentState {
                    index: 0,
                    start: 0,
                    current: 250,
                    end: 499,
                    completed: false,
                },
                SegmentState {
                    index: 1,
                    start: 500,
                    current: 500,
                    end: 999,
                    completed: false,
                },
            ],
            true,
        )
    }

    #[test]
    fn atomic_save_then_load_roundtrip() {
        let dir = std::env::temp_dir().join(format!("ld-meta-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let out = dir.join("file.iso");
        let meta_path = DownloadMetadata::meta_path_for(&out);
        let meta = sample();
        meta.save(&meta_path).unwrap();
        assert!(meta_path.exists());
        assert!(
            !DownloadMetadata::tmp_path_for(&out).exists(),
            "tmp must be renamed away"
        );
        let loaded = DownloadMetadata::load(&meta_path).unwrap();
        assert_eq!(loaded, meta);
        DownloadMetadata::remove_files(&out);
        assert!(!meta_path.exists());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn save_overwrites_existing_state_atomically() {
        let dir = std::env::temp_dir().join(format!("ld-meta2-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let out = dir.join("file.iso");
        let meta_path = DownloadMetadata::meta_path_for(&out);
        let mut meta = sample();
        meta.save(&meta_path).unwrap();
        meta.segments[0].current = 480;
        meta.save(&meta_path).unwrap();
        let loaded = DownloadMetadata::load(&meta_path).unwrap();
        assert_eq!(loaded.segments[0].current, 480);
        assert!(!DownloadMetadata::tmp_path_for(&out).exists());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn corrupted_json_is_reported() {
        let dir = std::env::temp_dir().join(format!("ld-meta3-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let p = dir.join("broken.ldmeta");
        std::fs::write(&p, "{ not json").unwrap();
        assert!(DownloadMetadata::load(&p).is_err());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn remaining_math() {
        let meta = sample();
        assert_eq!(meta.remaining_bytes(), Some(750));
        assert!(!meta.is_complete());
        let mut done = meta.clone();
        for s in &mut done.segments {
            s.current = s.end;
            s.completed = true;
        }
        assert!(done.is_complete());
        assert_eq!(done.remaining_bytes(), Some(0));
    }
}
