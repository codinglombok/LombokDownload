//! Node.js / TypeScript bindings for the LombokDownload engine (napi-rs).
//!
//! Async methods run on the napi-managed tokio runtime and return real
//! Promises to JavaScript. The type surface is mirrored in `index.d.ts`.

use napi::{Error, Result, Status};
use napi_derive::napi;

use lombokdownload_core::config::DownloadConfig;
use lombokdownload_core::engine::{DownloadEngine, DownloadRequest};

/// Outcome of one successful download.
#[napi(object)]
pub struct DownloadResult {
    pub url: String,
    pub output_path: String,
    pub bytes: f64,
    pub duration_secs: f64,
    pub avg_speed_bps: f64,
    pub resumed: bool,
    pub restarted: bool,
    pub sha256_verified: bool,
    pub segments_used: f64,
}

/// Result of one file inside a batch.
#[napi(object)]
pub struct FileResult {
    pub url: String,
    pub output_path: Option<String>,
    pub bytes: f64,
    pub success: bool,
    pub error: Option<String>,
    pub duration_secs: f64,
}

/// Aggregate batch summary.
#[napi(object)]
pub struct BatchResult {
    pub total: f64,
    pub succeeded: f64,
    pub failed: f64,
    pub results: Vec<FileResult>,
}

/// Tracked task status snapshot.
#[napi(object)]
pub struct TaskSnapshot {
    pub id: f64,
    pub url: String,
    pub status: String,
    pub bytes_done: f64,
    pub total_bytes: Option<f64>,
    pub output_path: Option<String>,
    pub error: Option<String>,
}

/// The LombokDownload engine, usable from JavaScript.
#[napi]
pub struct Downloader {
    engine: DownloadEngine,
}

#[napi]
impl Downloader {
    /// Creates an engine with the spec defaults plus optional overrides.
    #[napi(constructor)]
    pub fn new(
        #[napi(default = 3, ts_arg_type = "number")] max_concurrent_files: u32,
        #[napi(default = 4, ts_arg_type = "number")] segments_per_file: u32,
        #[napi(default = false, ts_arg_type = "boolean")] allow_private_network: bool,
        global_rate_limit_bps: Option<f64>,
        per_file_rate_limit_bps: Option<f64>,
    ) -> Result<Downloader> {
        let config = DownloadConfig {
            max_concurrent_files: max_concurrent_files as usize,
            segments_per_file: segments_per_file as usize,
            allow_private_network,
            global_rate_limit_bps: global_rate_limit_bps.map(|v| v as u64),
            per_file_rate_limit_bps: per_file_rate_limit_bps.map(|v| v as u64),
            ..DownloadConfig::default()
        };
        let engine = DownloadEngine::new(config)
            .map_err(|e| Error::new(Status::InvalidArg, e.to_string()))?;
        Ok(Downloader { engine })
    }

    /// Multi-segment download of one URL (async, returns a Promise).
    #[napi]
    pub async fn download(
        &self,
        url: String,
        output_dir: String,
        connections: Option<u32>,
        sha256: Option<String>,
    ) -> Result<DownloadResult> {
        let mut req = DownloadRequest::new(url, std::path::PathBuf::from(output_dir));
        req.connections = connections.map(|c| c as usize);
        req.sha256 = sha256;
        let outcome = self
            .engine
            .download(req)
            .await
            .map_err(|e| Error::new(Status::GenericFailure, e.to_string()))?;
        Ok(DownloadResult {
            url: outcome.url,
            output_path: outcome.output_path,
            bytes: outcome.bytes as f64,
            duration_secs: outcome.duration_secs,
            avg_speed_bps: outcome.avg_speed_bps,
            resumed: outcome.resumed,
            restarted: outcome.restarted,
            sha256_verified: outcome.sha256_verified,
            segments_used: outcome.segments_used as f64,
        })
    }

    /// Downloads every entry of a `.txt` / `.csv` batch file (async).
    #[napi]
    pub async fn download_batch_file(
        &self,
        path: String,
        output_dir: String,
    ) -> Result<BatchResult> {
        let content = std::fs::read_to_string(&path)
            .map_err(|e| Error::new(Status::GenericFailure, format!("cannot read {path}: {e}")))?;
        let parsed = if path.to_ascii_lowercase().ends_with(".csv") {
            lombokdownload_core::parse_csv_batch(&content)
        } else {
            lombokdownload_core::parse_txt_batch(&content)
        }
        .map_err(|e| Error::new(Status::InvalidArg, e.to_string()))?;
        let summary = self
            .engine
            .download_batch(&parsed, &std::path::PathBuf::from(output_dir))
            .await
            .map_err(|e| Error::new(Status::GenericFailure, e.to_string()))?;
        Ok(BatchResult {
            total: summary.total as f64,
            succeeded: summary.succeeded as f64,
            failed: summary.failed as f64,
            results: summary
                .results
                .iter()
                .map(|r| FileResult {
                    url: r.url.clone(),
                    output_path: r.output_path.clone(),
                    bytes: r.bytes as f64,
                    success: r.success,
                    error: r.error.clone(),
                    duration_secs: r.duration_secs,
                })
                .collect(),
        })
    }

    /// Resumes a download from an existing `.ldmeta` file (async).
    #[napi]
    pub async fn resume(&self, meta_path: String) -> Result<DownloadResult> {
        let outcome = self
            .engine
            .resume(&std::path::PathBuf::from(meta_path))
            .await
            .map_err(|e| Error::new(Status::GenericFailure, e.to_string()))?;
        Ok(DownloadResult {
            url: outcome.url,
            output_path: outcome.output_path,
            bytes: outcome.bytes as f64,
            duration_secs: outcome.duration_secs,
            avg_speed_bps: outcome.avg_speed_bps,
            resumed: outcome.resumed,
            restarted: outcome.restarted,
            sha256_verified: outcome.sha256_verified,
            segments_used: outcome.segments_used as f64,
        })
    }

    /// Pauses a running task.
    #[napi]
    pub fn pause_task(&self, task_id: f64) -> Result<()> {
        self.engine
            .pause_task(task_id as u64)
            .map_err(|e| Error::new(Status::InvalidArg, e.to_string()))
    }

    /// Resumes a paused task.
    #[napi]
    pub fn resume_task(&self, task_id: f64) -> Result<()> {
        self.engine
            .resume_task(task_id as u64)
            .map_err(|e| Error::new(Status::InvalidArg, e.to_string()))
    }

    /// Snapshot of all tracked tasks.
    #[napi]
    pub fn task_snapshot(&self) -> Vec<TaskSnapshot> {
        self.engine
            .task_snapshot()
            .into_iter()
            .map(|t| TaskSnapshot {
                id: t.id as f64,
                url: t.url,
                status: format!("{:?}", t.status).to_lowercase(),
                bytes_done: t.bytes_done as f64,
                total_bytes: t.total_bytes.map(|v| v as f64),
                output_path: t.output_path,
                error: t.error,
            })
            .collect()
    }

    /// Engine version string.
    #[napi]
    pub fn engine_version(&self) -> String {
        lombokdownload_core::VERSION.to_string()
    }
}
