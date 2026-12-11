//! The download engine: multi-segment HTTP acceleration with dynamic
//! work-stealing, crash-safe resume, a bounded batch queue with exponential
//! backoff, and a per-task control/status registry.

use std::io::SeekFrom;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, RwLock};
use std::time::{Duration, Instant};

use rand::Rng;
use reqwest::header::{IF_RANGE, RANGE};
use reqwest::StatusCode;
use serde::Serialize;
use tokio::io::{AsyncReadExt, AsyncSeekExt, AsyncWriteExt};
use tokio::sync::{OwnedSemaphorePermit, Semaphore};
use tokio::task::JoinSet;

use crate::batch_parser::BatchEntry;
use crate::config::{DownloadConfig, MAX_CONCURRENT_FILES_LIMIT, SEGMENTS_PER_FILE_LIMIT};
use crate::error::DownloadError;
use crate::logger::{LogEntry, RotatingLogger};
use crate::metadata::{DownloadMetadata, SegmentState};
use crate::security::{resolve_safe_output_path, validate_url_security_resolved};
use crate::segmenter::{
    plan_segments, probe_file, probe_file as probe, FileProbe, SharedSegments, TokenBucket,
    MIN_STEAL_BYTES,
};

/// Status of one tracked download task.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum TaskStatus {
    /// Registered, waiting for a concurrency permit.
    Queued,
    /// Actively downloading.
    Running,
    /// Paused via `pause_task`.
    Paused,
    /// Finished successfully.
    Completed,
    /// Finished with an error.
    Failed,
}

/// Snapshot of one task for status reporting (Native Messaging `get_status`).
#[derive(Debug, Clone, Serialize)]
pub struct TaskInfo {
    pub id: u64,
    pub url: String,
    pub status: TaskStatus,
    pub bytes_done: u64,
    pub total_bytes: Option<u64>,
    pub output_path: Option<String>,
    pub error: Option<String>,
}

struct TaskRecord {
    info: TaskInfo,
    pause: Arc<AtomicBool>,
}

/// Request for a single download.
#[derive(Debug, Clone)]
pub struct DownloadRequest {
    /// Source URL (`http` / `https` only).
    pub url: String,
    /// Directory the file is written into (created on demand).
    pub output_dir: PathBuf,
    /// Optional explicit file name (sanitized; default: URL / `Content-Disposition`).
    pub filename: Option<String>,
    /// Optional subdirectory inside `output_dir`.
    pub subdir: Option<String>,
    /// Optional segment-count override for this file (1..=32).
    pub connections: Option<usize>,
    /// Optional expected SHA-256 hex digest of the completed file.
    pub sha256: Option<String>,
}

impl DownloadRequest {
    /// Minimal request: URL + output directory.
    pub fn new(url: impl Into<String>, output_dir: impl Into<PathBuf>) -> Self {
        Self {
            url: url.into(),
            output_dir: output_dir.into(),
            filename: None,
            subdir: None,
            connections: None,
            sha256: None,
        }
    }
}

/// Result of one successful download.
#[derive(Debug, Clone, Serialize)]
pub struct DownloadOutcome {
    pub url: String,
    pub output_path: String,
    pub bytes: u64,
    pub duration_secs: f64,
    pub avg_speed_bps: f64,
    /// `true` when the download continued from an existing `.ldmeta` state.
    pub resumed: bool,
    /// `true` when a stale `.ldmeta` forced a safe restart from scratch.
    pub restarted: bool,
    /// `true` when the optional SHA-256 check matched.
    pub sha256_verified: bool,
    pub segments_used: usize,
}

/// Result of one file inside a batch (success or failure).
#[derive(Debug, Clone, Serialize)]
pub struct FileOutcome {
    pub url: String,
    pub output_path: Option<String>,
    pub bytes: u64,
    pub success: bool,
    pub error: Option<String>,
    pub duration_secs: f64,
}

/// Aggregate result of a batch run.
#[derive(Debug, Clone, Serialize)]
pub struct BatchSummary {
    pub total: usize,
    pub succeeded: usize,
    pub failed: usize,
    pub results: Vec<FileOutcome>,
}

struct EngineInner {
    config: RwLock<DownloadConfig>,
    client: reqwest::Client,
    semaphore: Arc<Semaphore>,
    spare_permits: Mutex<Vec<OwnedSemaphorePermit>>,
    tasks: Mutex<Vec<TaskRecord>>,
    logger: RwLock<Option<Arc<RotatingLogger>>>,
    global_limiter: Option<Arc<TokenBucket>>,
}

/// The LombokDownload download engine. Cheap to clone; all state is shared.
#[derive(Clone)]
pub struct DownloadEngine {
    inner: Arc<EngineInner>,
}

impl DownloadEngine {
    /// Builds an engine from a validated configuration.
    pub fn new(config: DownloadConfig) -> Result<Self, DownloadError> {
        config.validate()?;
        let allow_private = config.allow_private_network;
        let max_concurrent_files = config.max_concurrent_files;
        let client = reqwest::Client::builder()
            .user_agent(concat!("LombokDownload/", env!("CARGO_PKG_VERSION")))
            .connect_timeout(Duration::from_secs(30))
            .read_timeout(Duration::from_secs(120))
            .redirect(ssrf_redirect_policy(allow_private))
            .dns_resolver(Arc::new(SsrfResolver {
                allow_private_network: allow_private,
            }))
            .build()?;
        let global_limiter = config
            .global_rate_limit_bps
            .map(TokenBucket::new)
            .map(Arc::new);
        Ok(Self {
            inner: Arc::new(EngineInner {
                config: RwLock::new(config),
                client,
                semaphore: Arc::new(Semaphore::new(max_concurrent_files)),
                spare_permits: Mutex::new(Vec::new()),
                tasks: Mutex::new(Vec::new()),
                logger: RwLock::new(None),
                global_limiter,
            }),
        })
    }

    /// Builds an engine with the default (spec) configuration.
    pub fn with_defaults() -> Result<Self, DownloadError> {
        Self::new(DownloadConfig::default())
    }

    /// Attaches the rotating `.txt` activity logger.
    pub fn attach_logger(&self, logger: Arc<RotatingLogger>) {
        if let Ok(mut guard) = self.inner.logger.write() {
            *guard = Some(logger);
        }
    }

    /// Current (validated) configuration snapshot.
    pub fn config(&self) -> DownloadConfig {
        self.inner
            .config
            .read()
            .map(|c| c.clone())
            .unwrap_or_default()
    }

    /// Adjusts `max_concurrent_files` at runtime (safe range `1..=16`).
    ///
    /// Increases take effect immediately. Decreases take away currently
    /// *free* permits; tasks already holding a permit finish first.
    pub fn set_max_concurrent_files(&self, n: usize) -> Result<(), DownloadError> {
        if !(1..=MAX_CONCURRENT_FILES_LIMIT).contains(&n) {
            return Err(DownloadError::InvalidConfig(format!(
                "max_concurrent_files must be in 1..={MAX_CONCURRENT_FILES_LIMIT}, got {n}"
            )));
        }
        let mut cfg = self
            .inner
            .config
            .write()
            .map_err(|_| DownloadError::InvalidConfig("config lock poisoned".into()))?;
        let old = cfg.max_concurrent_files;
        if n == old {
            return Ok(());
        }
        if n > old {
            let needed = n - old;
            let mut returned = 0usize;
            let mut spare = self
                .inner
                .spare_permits
                .lock()
                .map_err(|_| DownloadError::InvalidConfig("permit lock poisoned".into()))?;
            while returned < needed && !spare.is_empty() {
                spare.pop();
                returned += 1; // dropping the permit hands it back to the semaphore
            }
            drop(spare);
            if needed > returned {
                self.inner.semaphore.add_permits(needed - returned);
            }
        } else {
            let take = old - n;
            let mut spare = self
                .inner
                .spare_permits
                .lock()
                .map_err(|_| DownloadError::InvalidConfig("permit lock poisoned".into()))?;
            for _ in 0..take {
                if let Ok(p) = self.inner.semaphore.clone().try_acquire_owned() {
                    // Holding the permit keeps it out of circulation; it is
                    // handed back to the semaphore when the config grows.
                    spare.push(p);
                } else {
                    break; // all permits busy; reduction applies as they free up is out of scope
                }
            }
        }
        cfg.max_concurrent_files = n;
        Ok(())
    }

    // ---------------------------------------------------------------- tasks

    fn register_task(&self, url: &str) -> u64 {
        let mut tasks = self.inner.tasks.lock().unwrap_or_else(|e| e.into_inner());
        let id = tasks.len() as u64;
        tasks.push(TaskRecord {
            info: TaskInfo {
                id,
                url: url.to_string(),
                status: TaskStatus::Queued,
                bytes_done: 0,
                total_bytes: None,
                output_path: None,
                error: None,
            },
            pause: Arc::new(AtomicBool::new(false)),
        });
        id
    }

    fn set_task_status(&self, id: u64, status: TaskStatus) {
        if let Ok(mut tasks) = self.inner.tasks.lock() {
            if let Some(rec) = tasks.get_mut(id as usize) {
                rec.info.status = status;
            }
        }
    }

    fn set_task_totals(&self, id: u64, total: Option<u64>, output_path: Option<&Path>) {
        if let Ok(mut tasks) = self.inner.tasks.lock() {
            if let Some(rec) = tasks.get_mut(id as usize) {
                rec.info.total_bytes = total;
                rec.info.output_path = output_path.map(|p| p.display().to_string());
            }
        }
    }

    fn finalize_task(&self, id: u64, error: Option<&DownloadError>) {
        if let Ok(mut tasks) = self.inner.tasks.lock() {
            if let Some(rec) = tasks.get_mut(id as usize) {
                match error {
                    None => rec.info.status = TaskStatus::Completed,
                    Some(e) => {
                        rec.info.status = TaskStatus::Failed;
                        rec.info.error = Some(e.to_string());
                    }
                }
            }
        }
    }

    /// Pauses a running task (segments park between chunks; state is saved).
    pub fn pause_task(&self, id: u64) -> Result<(), DownloadError> {
        let tasks = self.inner.tasks.lock().unwrap_or_else(|e| e.into_inner());
        let rec = tasks
            .get(id as usize)
            .ok_or(DownloadError::UnknownTask(id))?;
        rec.pause.store(true, Ordering::SeqCst);
        if rec.info.status == TaskStatus::Running {
            // lock already held; mutate through the same guard
            let mut tasks = tasks;
            tasks[id as usize].info.status = TaskStatus::Paused;
        }
        Ok(())
    }

    /// Resumes a paused task.
    pub fn resume_task(&self, id: u64) -> Result<(), DownloadError> {
        let mut tasks = self.inner.tasks.lock().unwrap_or_else(|e| e.into_inner());
        let rec = tasks
            .get(id as usize)
            .ok_or(DownloadError::UnknownTask(id))?;
        rec.pause.store(false, Ordering::SeqCst);
        if tasks[id as usize].info.status == TaskStatus::Paused {
            tasks[id as usize].info.status = TaskStatus::Running;
        }
        Ok(())
    }

    /// Snapshot of all known tasks, ordered by id.
    pub fn task_snapshot(&self) -> Vec<TaskInfo> {
        let tasks = self.inner.tasks.lock().unwrap_or_else(|e| e.into_inner());
        tasks.iter().map(|r| r.info.clone()).collect()
    }

    // -------------------------------------------------------------- logging

    #[allow(clippy::too_many_arguments)]
    fn log_event(
        &self,
        status: &str,
        http_code: u16,
        bytes: u64,
        avg_speed_bps: Option<f64>,
        filename: &str,
        url: &str,
        error: Option<&str>,
    ) {
        let logger = self
            .inner
            .logger
            .read()
            .unwrap_or_else(|e| e.into_inner())
            .clone();
        if let Some(logger) = logger {
            let _ = logger.log(&LogEntry {
                status,
                http_code,
                bytes,
                avg_speed_bps,
                filename,
                url,
                error,
            });
        }
    }

    // ------------------------------------------------------------- download

    /// Downloads a single file (bypasses the batch concurrency gate).
    pub async fn download(&self, req: DownloadRequest) -> Result<DownloadOutcome, DownloadError> {
        let task_id = self.register_task(&req.url);
        self.set_task_status(task_id, TaskStatus::Running);
        match self.download_core(task_id, req).await {
            Ok(outcome) => {
                self.finalize_task(task_id, None);
                Ok(outcome)
            }
            Err(e) => {
                self.finalize_task(task_id, Some(&e));
                Err(e)
            }
        }
    }

    /// Resumes a download from an explicit `.ldmeta` path.
    pub async fn resume(&self, meta_path: &Path) -> Result<DownloadOutcome, DownloadError> {
        let meta = DownloadMetadata::load(meta_path)?;
        let output_path = meta.output_path.clone();
        let task_id = self.register_task(&meta.url);
        self.set_task_status(task_id, TaskStatus::Running);
        let result = self.resume_flow(task_id, &meta, &output_path).await;
        match result {
            Ok(outcome) => {
                self.finalize_task(task_id, None);
                Ok(outcome)
            }
            Err(e) => {
                self.finalize_task(task_id, Some(&e));
                Err(e)
            }
        }
    }

    async fn resume_flow(
        &self,
        task_id: u64,
        meta: &DownloadMetadata,
        output_path: &Path,
    ) -> Result<DownloadOutcome, DownloadError> {
        let cfg = self.config();
        let url = validate_url_security_resolved(&meta.url, cfg.allow_private_network).await?;
        let started = Instant::now();
        let req_sha = meta.sha256.clone();
        let probe = probe(&self.inner.client, &url).await?;
        self.set_task_totals(task_id, probe.total_size, Some(output_path));

        match self
            .try_resume(task_id, meta, &probe, output_path, &cfg, started)
            .await
        {
            Ok(Some(outcome)) => Ok(outcome),
            Ok(None) => {
                // State unusable (validators/size changed, non-range meta,
                // or the output file no longer matches) → safe fresh start.
                DownloadMetadata::remove_files(output_path);
                self.log_event(
                    "RESTARTED",
                    0,
                    0,
                    None,
                    &file_name_of(output_path),
                    &meta.url,
                    Some("resume state unusable; restarting from scratch"),
                );
                self.download_fresh(
                    task_id,
                    &url,
                    &probe,
                    output_path,
                    req_sha.as_deref(),
                    &cfg,
                    started,
                )
                .await
            }
            Err(DownloadError::ServerFileChanged) => {
                self.log_event(
                    "RESTARTED",
                    0,
                    0,
                    None,
                    &file_name_of(output_path),
                    &meta.url,
                    Some("server file changed; restarting from scratch"),
                );
                DownloadMetadata::remove_files(output_path);
                self.download_fresh(
                    task_id,
                    &url,
                    &probe,
                    output_path,
                    req_sha.as_deref(),
                    &cfg,
                    started,
                )
                .await
            }
            Err(e) => Err(e),
        }
    }

    async fn download_core(
        &self,
        task_id: u64,
        req: DownloadRequest,
    ) -> Result<DownloadOutcome, DownloadError> {
        let started = Instant::now();
        let cfg = self.config();
        let url = validate_url_security_resolved(&req.url, cfg.allow_private_network).await?;

        let probe = probe_file(&self.inner.client, &url).await?;
        let base_name = req
            .filename
            .clone()
            .or_else(|| probe.suggested_filename.clone())
            .or_else(|| url_basename(&url))
            .unwrap_or_else(|| "download.bin".to_string());
        let combined = match &req.subdir {
            Some(sub) => format!("{sub}/{base_name}"),
            None => base_name,
        };
        let output_path = resolve_safe_output_path(&req.output_dir, &combined)?;
        self.set_task_totals(task_id, probe.total_size, Some(&output_path));

        let meta_path = DownloadMetadata::meta_path_for(&output_path);
        if meta_path.exists() {
            match DownloadMetadata::load(&meta_path) {
                Ok(meta) => {
                    match self
                        .try_resume(task_id, &meta, &probe, &output_path, &cfg, started)
                        .await
                    {
                        Ok(Some(outcome)) => return Ok(outcome),
                        Ok(None) => {
                            DownloadMetadata::remove_files(&output_path);
                            self.log_event(
                                "RESTARTED",
                                0,
                                0,
                                None,
                                &file_name_of(&output_path),
                                &req.url,
                                Some("resume state unusable; restarting from scratch"),
                            );
                        }
                        Err(DownloadError::ServerFileChanged) => {
                            self.log_event(
                                "RESTARTED",
                                0,
                                0,
                                None,
                                &file_name_of(&output_path),
                                &req.url,
                                Some("server file changed; restarting from scratch"),
                            );
                            DownloadMetadata::remove_files(&output_path);
                        }
                        Err(e) => return Err(e),
                    }
                }
                Err(_) => {
                    // Corrupt metadata after a hard crash: remove and restart.
                    DownloadMetadata::remove_files(&output_path);
                }
            }
        }
        self.download_fresh(
            task_id,
            &url,
            &probe,
            &output_path,
            req.sha256.as_deref(),
            &cfg,
            started,
        )
        .await
    }

    #[allow(clippy::too_many_arguments)]
    async fn try_resume(
        &self,
        task_id: u64,
        meta: &DownloadMetadata,
        probe: &FileProbe,
        output_path: &Path,
        cfg: &DownloadConfig,
        started: Instant,
    ) -> Result<Option<DownloadOutcome>, DownloadError> {
        // Validator mismatch (ETag preferred, Last-Modified fallback)?
        let validator_changed = match (&probe.etag, &meta.etag) {
            (Some(p), Some(m)) => p != m,
            _ => match (&probe.last_modified, &meta.last_modified) {
                (Some(p), Some(m)) => p != m,
                _ => false,
            },
        };
        let size_changed = match (probe.total_size, meta.total_size) {
            (Some(p), Some(m)) => p != m,
            _ => false,
        };
        if validator_changed || size_changed {
            // The server file is not the one this state belongs to.
            return Err(DownloadError::ServerFileChanged);
        }
        if !meta.used_range {
            // Non-range downloads cannot skip bytes safely; restart.
            return Ok(None);
        }
        // The output file must exist and match the declared size exactly,
        // otherwise the on-disk data cannot be trusted.
        match (meta.total_size, tokio::fs::metadata(output_path).await) {
            (Some(total), Ok(fm)) if fm.len() != total => return Ok(None),
            (Some(_), Err(_)) => return Ok(None),
            _ => {}
        }
        if meta.is_complete() {
            // Crash happened after the last byte but before cleanup.
            let outcome = self
                .finish_download(task_id, output_path, meta, started, true, false)
                .await?;
            return Ok(Some(outcome));
        }

        let url =
            url::Url::parse(&meta.url).map_err(|_| DownloadError::InvalidUrl(meta.url.clone()))?;
        self.log_event(
            "RESUMED",
            0,
            0,
            None,
            &file_name_of(output_path),
            &meta.url,
            None,
        );
        let shared = Arc::new(SharedSegments::new(meta.segments.clone()));
        let if_range = meta.etag.clone().or_else(|| meta.last_modified.clone());
        match self
            .run_workers(
                task_id,
                &url,
                output_path,
                shared.clone(),
                meta,
                true,
                if_range,
                cfg,
            )
            .await
        {
            Ok(()) => {
                let outcome = self
                    .finish_download(task_id, output_path, meta, started, true, false)
                    .await?;
                Ok(Some(outcome))
            }
            Err(e) => {
                // Persist the latest state so a later resume can continue.
                let snapshot = SharedSegments::snapshot(&shared);
                let mut m = meta.clone();
                m.segments = snapshot;
                let _ = m
                    .with_fresh_timestamp()
                    .save(&DownloadMetadata::meta_path_for(output_path));
                Err(e)
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    async fn download_fresh(
        &self,
        task_id: u64,
        url: &url::Url,
        probe: &FileProbe,
        output_path: &Path,
        sha256: Option<&str>,
        cfg: &DownloadConfig,
        started: Instant,
    ) -> Result<DownloadOutcome, DownloadError> {
        let total = probe.total_size;
        let use_range = probe.supports_range && total.is_some();
        let k = if use_range {
            req_connections(cfg, None)
        } else {
            1
        };

        let empty_file = total == Some(0);
        let segments: Vec<SegmentState> = if empty_file {
            Vec::new()
        } else if use_range {
            let t = total.unwrap_or(0);
            plan_segments(t, k)
                .into_iter()
                .enumerate()
                .map(|(i, (s, e))| SegmentState {
                    index: i,
                    start: s,
                    current: s,
                    end: e,
                    completed: false,
                })
                .collect()
        } else {
            vec![SegmentState {
                index: 0,
                start: 0,
                current: 0,
                end: u64::MAX,
                completed: false,
            }]
        };

        let meta = DownloadMetadata::new(
            url.to_string(),
            output_path.to_path_buf(),
            probe.etag.clone(),
            probe.last_modified.clone(),
            total,
            sha256.map(String::from),
            segments,
            use_range,
        );
        let meta_path = DownloadMetadata::meta_path_for(output_path);
        meta.save(&meta_path)?;

        if let Some(t) = total {
            // Preallocate the exact file size so segments can write in place.
            let f = tokio::fs::File::create(output_path).await?;
            f.set_len(t).await?;
            f.sync_all().await?;
        }

        let run = async {
            let shared = Arc::new(SharedSegments::new(meta.segments.clone()));
            self.run_workers(
                task_id,
                url,
                output_path,
                shared,
                &meta,
                use_range,
                None,
                cfg,
            )
            .await
        };

        let result = if empty_file { Ok(()) } else { run.await };

        match result {
            Ok(()) => {
                let outcome = self
                    .finish_download(task_id, output_path, &meta, started, false, false)
                    .await?;
                Ok(outcome)
            }
            Err(DownloadError::RangeNotSupported) if use_range => {
                // The server announced range support but answered 200 on a
                // ranged GET. Fall back to a single-stream download.
                self.log_event(
                    "INFO",
                    0,
                    0,
                    None,
                    &file_name_of(output_path),
                    &meta.url,
                    Some("server rejected ranges; falling back to single stream"),
                );
                DownloadMetadata::remove_files(output_path);
                let segments = vec![SegmentState {
                    index: 0,
                    start: 0,
                    current: 0,
                    end: u64::MAX,
                    completed: false,
                }];
                let meta = DownloadMetadata::new(
                    url.to_string(),
                    output_path.to_path_buf(),
                    probe.etag.clone(),
                    probe.last_modified.clone(),
                    total,
                    sha256.map(String::from),
                    segments,
                    false,
                );
                meta.save(&meta_path)?;
                if let Some(t) = total {
                    let f = tokio::fs::File::create(output_path).await?;
                    f.set_len(t).await?;
                    f.sync_all().await?;
                }
                let shared = Arc::new(SharedSegments::new(meta.segments.clone()));
                self.run_workers(task_id, url, output_path, shared, &meta, false, None, cfg)
                    .await?;
                let outcome = self
                    .finish_download(task_id, output_path, &meta, started, false, false)
                    .await?;
                Ok(outcome)
            }
            Err(e) => Err(e),
        }
    }

    #[allow(clippy::too_many_arguments)]
    async fn run_workers(
        &self,
        task_id: u64,
        url: &url::Url,
        output_path: &Path,
        shared: Arc<SharedSegments>,
        meta: &DownloadMetadata,
        use_range: bool,
        if_range: Option<String>,
        cfg: &DownloadConfig,
    ) -> Result<(), DownloadError> {
        let file_limiter = cfg
            .per_file_rate_limit_bps
            .map(TokenBucket::new)
            .map(Arc::new);
        let pause = {
            let tasks = self.inner.tasks.lock().unwrap_or_else(|e| e.into_inner());
            tasks
                .get(task_id as usize)
                .map(|r| r.pause.clone())
                .ok_or(DownloadError::UnknownTask(task_id))?
        };

        // Periodic crash-safe metadata saver (atomic write-then-rename).
        let saver_flag = Arc::new(AtomicBool::new(false));
        let saver = {
            let flag = saver_flag.clone();
            let shared = shared.clone();
            let meta = meta.clone();
            let meta_path = DownloadMetadata::meta_path_for(output_path);
            tokio::spawn(async move {
                let mut tick = tokio::time::interval(Duration::from_millis(500));
                tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
                while !flag.load(Ordering::Relaxed) {
                    tick.tick().await;
                    let mut m = meta.clone();
                    m.segments = shared.snapshot();
                    let _ = m.with_fresh_timestamp().save(&meta_path);
                }
            })
        };

        let inner = self.inner.clone();
        let progress: Arc<dyn Fn(u64) + Send + Sync> = Arc::new(move |delta| {
            if let Ok(mut tasks) = inner.tasks.lock() {
                if let Some(rec) = tasks.get_mut(task_id as usize) {
                    rec.info.bytes_done += delta;
                }
            }
        });

        let incomplete: Vec<usize> = shared
            .snapshot()
            .iter()
            .enumerate()
            .filter(|(_, s)| !s.completed)
            .map(|(i, _)| i)
            .collect();

        let mut handles = Vec::with_capacity(incomplete.len());
        for seg_idx in incomplete {
            handles.push(tokio::spawn(run_segment_worker(
                self.inner.client.clone(),
                url.clone(),
                Arc::from(output_path.to_path_buf()),
                shared.clone(),
                seg_idx,
                file_limiter.clone(),
                self.inner.global_limiter.clone(),
                pause.clone(),
                use_range,
                if_range.clone(),
                cfg.max_retries_per_segment,
                cfg.request_delay_ms,
                progress.clone(),
            )));
        }

        let mut join_err: Option<DownloadError> = None;
        for h in handles {
            match h.await {
                Ok(Ok(())) => {}
                Ok(Err(e)) => {
                    // The first fatal error was already recorded in `shared`.
                    if join_err.is_none() {
                        join_err = Some(e);
                    }
                }
                Err(join) => {
                    if join_err.is_none() {
                        join_err = Some(DownloadError::Aborted(format!(
                            "segment worker panicked: {join}"
                        )));
                    }
                }
            }
        }

        saver_flag.store(true, Ordering::Relaxed);
        saver.abort();

        let recorded = shared
            .first_error
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .take();
        if recorded.is_some() || join_err.is_some() {
            // Persist the latest progress so a later resume can continue.
            let mut m = meta.clone();
            m.segments = shared.snapshot();
            let _ = m
                .with_fresh_timestamp()
                .save(&DownloadMetadata::meta_path_for(output_path));
        }
        if let Some(err) = recorded.or(join_err) {
            return Err(err);
        }
        let snap = shared.snapshot();
        if !snap.iter().all(|s| s.completed) {
            return Err(DownloadError::Aborted("not all segments completed".into()));
        }
        Ok(())
    }

    async fn finish_download(
        &self,
        task_id: u64,
        output_path: &Path,
        meta: &DownloadMetadata,
        started: Instant,
        resumed: bool,
        restarted: bool,
    ) -> Result<DownloadOutcome, DownloadError> {
        // Truncate to the exact size (segments may have pre-allocated more)
        // and make everything durable before any cleanup.
        let file_len = match tokio::fs::metadata(output_path).await {
            Ok(m) => m.len(),
            Err(e) => return Err(e.into()),
        };
        if let Some(total) = meta.total_size {
            if file_len != total {
                let f = tokio::fs::OpenOptions::new()
                    .write(true)
                    .open(output_path)
                    .await?;
                f.set_len(total).await?;
            }
        }
        if let Ok(f) = tokio::fs::OpenOptions::new()
            .write(true)
            .open(output_path)
            .await
        {
            let _ = f.sync_all().await;
        }

        let bytes = meta.total_size.unwrap_or(file_len);
        let mut sha256_verified = false;
        if let Some(expected) = &meta.sha256 {
            let actual = sha256_file(output_path).await?;
            if !actual.eq_ignore_ascii_case(expected) {
                DownloadMetadata::remove_files(output_path);
                self.log_event(
                    "FAILED",
                    0,
                    bytes,
                    None,
                    &file_name_of(output_path),
                    &meta.url,
                    Some("checksum mismatch"),
                );
                return Err(DownloadError::ChecksumMismatch {
                    expected: expected.clone(),
                    actual,
                });
            }
            sha256_verified = true;
        }

        // `.ldmeta` is deleted only now: segments merged, fsync done,
        // checksum verified.
        DownloadMetadata::remove_files(output_path);

        let duration = started.elapsed();
        let speed = if duration.as_secs_f64() > 0.0 {
            bytes as f64 / duration.as_secs_f64()
        } else {
            0.0
        };
        self.log_event(
            "SUCCESS",
            200,
            bytes,
            Some(speed),
            &file_name_of(output_path),
            &meta.url,
            None,
        );
        let _ = task_id;
        Ok(DownloadOutcome {
            url: meta.url.clone(),
            output_path: output_path.display().to_string(),
            bytes,
            duration_secs: duration.as_secs_f64(),
            avg_speed_bps: speed,
            resumed,
            restarted,
            sha256_verified,
            segments_used: meta.segments.len().max(1),
        })
    }

    // ---------------------------------------------------------------- batch

    /// Runs a batch with bounded concurrency (`max_concurrent_files` permits),
    /// jittered queue delays and exponential backoff on HTTP 429/503.
    pub async fn download_batch(
        &self,
        entries: &[BatchEntry],
        output_dir: &Path,
    ) -> Result<BatchSummary, DownloadError> {
        if output_dir.as_os_str().is_empty() {
            return Err(DownloadError::InvalidConfig(
                "batch output directory is empty".into(),
            ));
        }
        let cfg = self.config();
        let mut set: JoinSet<(u64, FileOutcome)> = JoinSet::new();
        for entry in entries {
            let req = DownloadRequest {
                url: entry.url.clone(),
                output_dir: output_dir.to_path_buf(),
                filename: entry.filename.clone(),
                subdir: entry.subdir.clone(),
                connections: entry.connections,
                sha256: entry.sha256.clone(),
            };
            let task_id = self.register_task(&entry.url);
            let engine = self.clone();
            let line_no = entry.line_number;
            set.spawn(async move {
                let _permit = match engine.inner.semaphore.clone().acquire_owned().await {
                    Ok(p) => p,
                    Err(e) => {
                        return (
                            task_id,
                            FileOutcome {
                                url: req.url.clone(),
                                output_path: None,
                                bytes: 0,
                                success: false,
                                error: Some(format!("semaphore closed: {e}")),
                                duration_secs: 0.0,
                            },
                        );
                    }
                };
                // Jittered queue pacing (spec: delay between queue starts +
                // jitter). A `queue_delay_ms` of 0 disables pacing entirely,
                // which integration tests use for deterministic overlap.
                if cfg.queue_delay_ms > 0 {
                    let jitter: u64 = rand::thread_rng().gen_range(0..250);
                    tokio::time::sleep(Duration::from_millis(
                        cfg.queue_delay_ms.saturating_add(jitter),
                    ))
                    .await;
                }
                engine.set_task_status(task_id, TaskStatus::Running);
                let started = Instant::now();
                let mut attempt = 0u32;
                loop {
                    match engine.download_core(task_id, req.clone()).await {
                        Ok(outcome) => {
                            return (
                                task_id,
                                FileOutcome {
                                    url: outcome.url,
                                    output_path: Some(outcome.output_path),
                                    bytes: outcome.bytes,
                                    success: true,
                                    error: None,
                                    duration_secs: outcome.duration_secs,
                                },
                            );
                        }
                        Err(e) if e.is_retryable() && attempt < cfg.max_retries_per_file => {
                            attempt += 1;
                            let jitter: u64 = rand::thread_rng().gen_range(0..250);
                            let backoff = cfg
                                .request_delay_ms
                                .saturating_mul(1u64 << attempt.min(6))
                                .saturating_add(jitter);
                            engine.log_event(
                                "RETRY",
                                0,
                                0,
                                None,
                                "-",
                                &req.url,
                                Some(&format!(
                                    "attempt {attempt}/{} failed ({e}); backing off {backoff} ms (batch line {line_no})",
                                    cfg.max_retries_per_file
                                )),
                            );
                            tokio::time::sleep(Duration::from_millis(backoff)).await;
                        }
                        Err(e) => {
                            return (
                                task_id,
                                FileOutcome {
                                    url: req.url.clone(),
                                    output_path: None,
                                    bytes: 0,
                                    success: false,
                                    error: Some(e.to_string()),
                                    duration_secs: started.elapsed().as_secs_f64(),
                                },
                            );
                        }
                    }
                }
            });
        }

        let mut results = Vec::with_capacity(entries.len());
        while let Some(joined) = set.join_next().await {
            match joined {
                Ok((task_id, outcome)) => {
                    if outcome.success {
                        self.finalize_task(task_id, None);
                    } else {
                        let err = DownloadError::Aborted(
                            outcome.error.clone().unwrap_or_else(|| "failed".into()),
                        );
                        self.finalize_task(task_id, Some(&err));
                    }
                    results.push(outcome);
                }
                Err(join) => {
                    results.push(FileOutcome {
                        url: "-".into(),
                        output_path: None,
                        bytes: 0,
                        success: false,
                        error: Some(format!("batch task panicked: {join}")),
                        duration_secs: 0.0,
                    });
                }
            }
        }
        let succeeded = results.iter().filter(|r| r.success).count();
        Ok(BatchSummary {
            total: results.len(),
            succeeded,
            failed: results.len() - succeeded,
            results,
        })
    }
}

fn req_connections(cfg: &DownloadConfig, per_file: Option<usize>) -> usize {
    per_file
        .unwrap_or(cfg.segments_per_file)
        .clamp(1, SEGMENTS_PER_FILE_LIMIT)
}

fn file_name_of(path: &Path) -> String {
    path.file_name()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_else(|| "-".to_string())
}

/// Last path segment of a URL as a filename candidate.
pub fn url_basename(url: &url::Url) -> Option<String> {
    let seg = url.path_segments()?.next_back()?;
    let decoded = crate::segmenter::percent_decode_str(seg);
    let trimmed = decoded.trim();
    if trimmed.is_empty() || trimmed == "/" {
        None
    } else {
        Some(trimmed.to_string())
    }
}

async fn sha256_file(path: &Path) -> Result<String, DownloadError> {
    use sha2::{Digest, Sha256};
    let mut f = tokio::fs::File::open(path).await?;
    let mut hasher = Sha256::new();
    let mut buf = vec![0u8; 64 * 1024];
    loop {
        let n = f.read(&mut buf).await?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
    }
    Ok(hasher
        .finalize()
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect::<String>())
}

async fn backoff_sleep(base_ms: u64, attempt: u32) {
    let jitter: u64 = rand::thread_rng().gen_range(0..250);
    let ms = base_ms
        .saturating_mul(1u64 << attempt.min(6))
        .saturating_add(jitter);
    tokio::time::sleep(Duration::from_millis(ms)).await;
}

/// The segment worker: downloads one inclusive byte range, retries transient
/// failures with exponential backoff, and participates in dynamic
/// work-stealing when it finishes early.
#[allow(clippy::too_many_arguments)]
async fn run_segment_worker(
    client: reqwest::Client,
    url: url::Url,
    file_path: Arc<PathBuf>,
    shared: Arc<SharedSegments>,
    mut my_seg: usize,
    file_limiter: Option<Arc<TokenBucket>>,
    global_limiter: Option<Arc<TokenBucket>>,
    pause: Arc<AtomicBool>,
    use_range: bool,
    if_range: Option<String>,
    max_retries: u32,
    retry_base_ms: u64,
    on_progress: Arc<dyn Fn(u64) + Send + Sync>,
) -> Result<(), DownloadError> {
    let mut file = tokio::fs::OpenOptions::new()
        .create(true)
        .write(true)
        .truncate(false)
        .open(&*file_path)
        .await?;

    'worker: loop {
        if shared.aborted.load(Ordering::SeqCst) {
            return Err(DownloadError::Aborted("cancelled".into()));
        }
        // Own segment completed? Try to steal work, otherwise retire.
        {
            let mut segs = shared.segs.lock().unwrap_or_else(|e| e.into_inner());
            if segs[my_seg].completed {
                if let Some(new_idx) = try_steal(&mut segs) {
                    my_seg = new_idx;
                    drop(segs);
                    continue 'worker;
                }
                return Ok(());
            }
        }
        let (mut cur, end) = {
            let segs = shared.segs.lock().unwrap_or_else(|e| e.into_inner());
            (segs[my_seg].current, segs[my_seg].end)
        };

        // Defensive heal for hand-edited or edge-case metadata: a segment
        // whose cursor is already past its end is complete by definition.
        if use_range && end != u64::MAX && cur > end {
            let mut segs = shared.segs.lock().unwrap_or_else(|e| e.into_inner());
            segs[my_seg].completed = true;
            if let Some(new_idx) = try_steal(&mut segs) {
                my_seg = new_idx;
                drop(segs);
                continue 'worker;
            }
            return Ok(());
        }

        let mut attempt = 0u32;
        'attempt: loop {
            if shared.aborted.load(Ordering::SeqCst) {
                return Err(DownloadError::Aborted("cancelled".into()));
            }
            while pause.load(Ordering::SeqCst) {
                tokio::time::sleep(Duration::from_millis(200)).await;
            }

            let mut rb = client.get(url.clone());
            if use_range {
                let range = if end == u64::MAX {
                    format!("bytes={cur}-")
                } else {
                    format!("bytes={cur}-{end}")
                };
                rb = rb.header(RANGE, range);
                if let Some(ir) = &if_range {
                    rb = rb.header(IF_RANGE, ir);
                }
            }
            let resp = match rb.send().await {
                Ok(r) => r,
                Err(e) => {
                    if attempt < max_retries {
                        attempt += 1;
                        backoff_sleep(retry_base_ms, attempt).await;
                        continue 'attempt;
                    }
                    let err = DownloadError::Network(e);
                    shared.record_error(err);
                    return Err(DownloadError::Aborted(
                        "aborted: fatal error recorded".into(),
                    ));
                }
            };
            let status = resp.status();

            if status == StatusCode::TOO_MANY_REQUESTS || status == StatusCode::SERVICE_UNAVAILABLE
            {
                if attempt < max_retries {
                    attempt += 1;
                    if let Some(ra) = resp
                        .headers()
                        .get(reqwest::header::RETRY_AFTER)
                        .and_then(|v| v.to_str().ok())
                        .and_then(|v| v.parse::<u64>().ok())
                    {
                        tokio::time::sleep(Duration::from_secs(ra.min(60))).await;
                    } else {
                        backoff_sleep(retry_base_ms, attempt).await;
                    }
                    continue 'attempt;
                }
                let err = DownloadError::Http {
                    status: status.as_u16(),
                    url: url.to_string(),
                };
                shared.record_error(err);
                return Err(DownloadError::Aborted(
                    "aborted: fatal error recorded".into(),
                ));
            }
            if !status.is_success() {
                let err = DownloadError::Http {
                    status: status.as_u16(),
                    url: url.to_string(),
                };
                shared.record_error(err);
                return Err(DownloadError::Aborted(
                    "aborted: fatal error recorded".into(),
                ));
            }
            if status == StatusCode::OK && use_range {
                // The server ignored the Range request.
                let err = if if_range.is_some() {
                    DownloadError::ServerFileChanged
                } else {
                    DownloadError::RangeNotSupported
                };
                shared.record_error(err);
                return Err(DownloadError::Aborted(
                    "aborted: fatal error recorded".into(),
                ));
            }

            let mut resp = resp;
            let mut finished = false;
            while let Some(chunk) = match resp.chunk().await {
                Ok(c) => c,
                Err(e) => {
                    if attempt < max_retries {
                        attempt += 1;
                        backoff_sleep(retry_base_ms, attempt).await;
                        continue 'attempt;
                    }
                    let err = DownloadError::Network(e);
                    shared.record_error(err);
                    return Err(DownloadError::Aborted(
                        "aborted: fatal error recorded".into(),
                    ));
                }
            } {
                if shared.aborted.load(Ordering::SeqCst) {
                    return Err(DownloadError::Aborted("cancelled".into()));
                }
                while pause.load(Ordering::SeqCst) {
                    tokio::time::sleep(Duration::from_millis(200)).await;
                }
                let mut chunk = chunk;
                // A chunk may straddle this segment's boundary after a
                // steal; only bytes up to `end` belong to us.
                if use_range && end != u64::MAX && cur + (chunk.len() as u64) > end + 1 {
                    let take = (end + 1 - cur) as usize;
                    chunk.truncate(take);
                }
                if let Some(l) = &file_limiter {
                    l.acquire(chunk.len() as u64).await;
                }
                if let Some(g) = &global_limiter {
                    g.acquire(chunk.len() as u64).await;
                }
                file.seek(SeekFrom::Start(cur)).await?;
                if let Err(e) = file.write_all(&chunk).await {
                    let err = DownloadError::Io(e);
                    shared.record_error(err);
                    return Err(DownloadError::Aborted(
                        "aborted: fatal error recorded".into(),
                    ));
                }
                cur += chunk.len() as u64;
                {
                    let mut segs = shared.segs.lock().unwrap_or_else(|e| e.into_inner());
                    segs[my_seg].current = cur;
                }
                on_progress(chunk.len() as u64);
                if use_range && end != u64::MAX && cur > end {
                    {
                        let mut segs = shared.segs.lock().unwrap_or_else(|e| e.into_inner());
                        segs[my_seg].completed = true;
                    }
                    finished = true;
                    break;
                }
            }

            if finished {
                let mut segs = shared.segs.lock().unwrap_or_else(|e| e.into_inner());
                if let Some(new_idx) = try_steal(&mut segs) {
                    my_seg = new_idx;
                    drop(segs);
                    continue 'worker;
                }
                return Ok(());
            }
            if use_range && end != u64::MAX && cur <= end {
                // Server closed the connection before delivering the range.
                if attempt < max_retries {
                    attempt += 1;
                    backoff_sleep(retry_base_ms, attempt).await;
                    continue 'attempt;
                }
                let err = DownloadError::Io(std::io::Error::new(
                    std::io::ErrorKind::UnexpectedEof,
                    format!("connection closed before segment {my_seg} completed ({cur}/{end})"),
                ));
                shared.record_error(err);
                return Err(DownloadError::Aborted(
                    "aborted: fatal error recorded".into(),
                ));
            }
            // Open-ended single stream reached EOF: done.
            {
                let mut segs = shared.segs.lock().unwrap_or_else(|e| e.into_inner());
                segs[my_seg].completed = true;
                if let Some(new_idx) = try_steal(&mut segs) {
                    my_seg = new_idx;
                    drop(segs);
                    continue 'worker;
                }
            }
            return Ok(());
        }
    }
}

/// Bytes left in a segment (0 when completed, drained past `end`, or
/// open-ended). Saturating on purpose: a worker may have advanced `current`
/// one byte past `end` right before marking the segment completed.
fn remaining_of(s: &SegmentState) -> u64 {
    if s.completed || s.end == u64::MAX || s.current > s.end {
        0
    } else {
        s.end - s.current + 1
    }
}

/// Work-stealing: finds the active segment with the most bytes remaining and
/// splits off its upper half for this worker. Returns the new segment index.
fn try_steal(segs: &mut Vec<SegmentState>) -> Option<usize> {
    let mut best: Option<usize> = None;
    let mut best_rem = MIN_STEAL_BYTES;
    for (i, s) in segs.iter().enumerate() {
        let rem = remaining_of(s);
        if rem > best_rem {
            best_rem = rem;
            best = Some(i);
        }
    }
    let victim = best?;
    let rem = remaining_of(&segs[victim]);
    let steal = rem / 2;
    let new_start = segs[victim].end - steal + 1;
    segs[victim].end = new_start - 1;
    let new_index = segs.len();
    segs.push(SegmentState {
        index: new_index,
        start: new_start,
        current: new_start,
        end: new_start + steal - 1,
        completed: false,
    });
    Some(new_index)
}

/// Redirect policy that keeps SSRF protection active across every hop.
fn ssrf_redirect_policy(allow_private_network: bool) -> reqwest::redirect::Policy {
    reqwest::redirect::Policy::custom(move |attempt| {
        let too_many = attempt.previous().len() >= 10;
        if too_many {
            return attempt.error("too many redirects");
        }
        let url = attempt.url();
        let block_msg = {
            let mut msg = None;
            if url.scheme() != "http" && url.scheme() != "https" {
                msg = Some(format!("redirect to non-http scheme '{}'", url.scheme()));
            } else if !allow_private_network {
                if let Some(host) = url.host_str() {
                    let host = host.trim_matches(['[', ']']);
                    if let Ok(ip) = host.parse::<std::net::IpAddr>() {
                        if crate::security::is_private_ip(ip) {
                            msg = Some(format!("redirect to private address {ip}"));
                        }
                    }
                }
            }
            msg
        };
        if let Some(m) = block_msg {
            return attempt.error(m);
        }
        attempt.follow()
    })
}

/// DNS resolver that refuses to resolve hostnames pointing at private /
/// loopback networks (complete SSRF mitigation, redirects included).
#[derive(Debug, Clone, Copy)]
struct SsrfResolver {
    allow_private_network: bool,
}

impl reqwest::dns::Resolve for SsrfResolver {
    fn resolve(&self, name: reqwest::dns::Name) -> reqwest::dns::Resolving {
        let allow = self.allow_private_network;
        let host = name.as_str().to_string();
        Box::pin(async move {
            let mut addrs: Vec<std::net::SocketAddr> = Vec::new();
            match host.parse::<std::net::IpAddr>() {
                Ok(ip) => {
                    if !allow && crate::security::is_private_ip(ip) {
                        return Err(DownloadError::SsrfBlocked(format!(
                            "refusing to connect to private address {ip}"
                        ))
                        .into_boxed());
                    }
                    addrs.push(std::net::SocketAddr::new(ip, 0));
                }
                Err(_) => {
                    let resolved = tokio::net::lookup_host((host.as_str(), 0u16))
                        .await
                        .map_err(|e| -> Box<dyn std::error::Error + Send + Sync> { Box::new(e) })?;
                    for addr in resolved {
                        if !allow && crate::security::is_private_ip(addr.ip()) {
                            return Err(DownloadError::SsrfBlocked(format!(
                                "host {host} resolves to private address {}",
                                addr.ip()
                            ))
                            .into_boxed());
                        }
                        addrs.push(addr);
                    }
                }
            }
            if addrs.is_empty() {
                return Err(
                    DownloadError::InvalidUrl(format!("no addresses resolved for {host}"))
                        .into_boxed(),
                );
            }
            Ok(Box::new(addrs.into_iter()) as reqwest::dns::Addrs)
        })
    }
}

impl DownloadError {
    fn into_boxed(self) -> Box<dyn std::error::Error + Send + Sync> {
        Box::new(self)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn steal_splits_victim_and_appends_worker_segment() {
        let mut segs = vec![
            SegmentState {
                index: 0,
                start: 0,
                current: 0,
                end: 1_048_575,
                completed: false,
            },
            SegmentState {
                index: 1,
                start: 1_048_576,
                current: 1_048_576,
                end: 2_097_151,
                completed: false,
            },
        ];
        let new_idx = try_steal(&mut segs).expect("1 MiB segment must be stealable");
        assert_eq!(new_idx, 2);
        // Victim keeps the lower half.
        assert_eq!(segs[0].end, 524_287);
        // New segment covers the upper half.
        assert_eq!(segs[2].start, 524_288);
        assert_eq!(segs[2].end, 1_048_575);
        assert!(!segs[2].completed);
        // Nothing lost: victim -> stolen segment -> untouched segment stay
        // contiguous in file-offset order.
        assert_eq!(segs[2].start, segs[0].end + 1);
        assert_eq!(segs[1].start, segs[2].end + 1);
    }

    #[test]
    fn steal_refuses_tiny_and_completed_segments() {
        let mut segs = vec![
            SegmentState {
                index: 0,
                start: 0,
                current: 0,
                end: 255,
                completed: false,
            },
            SegmentState {
                index: 1,
                start: 256,
                current: 256,
                end: 511,
                completed: true,
            },
        ];
        assert!(try_steal(&mut segs).is_none());
        // Open-ended segments are never victims.
        let mut open = vec![SegmentState {
            index: 0,
            start: 0,
            current: 0,
            end: u64::MAX,
            completed: false,
        }];
        assert!(try_steal(&mut open).is_none());
    }

    #[test]
    fn url_basename_extracts_last_segment() {
        let u = url::Url::parse("https://cdn.example.com/path/to/archive.tar.gz").unwrap();
        assert_eq!(url_basename(&u).as_deref(), Some("archive.tar.gz"));
        let u2 = url::Url::parse("https://example.com/").unwrap();
        assert_eq!(url_basename(&u2), None);
    }

    #[test]
    #[allow(clippy::field_reassign_with_default)]
    fn engine_rejects_invalid_config() {
        let mut cfg = DownloadConfig::default();
        cfg.max_concurrent_files = 99;
        assert!(DownloadEngine::new(cfg).is_err());
    }

    #[test]
    fn engine_builds_with_defaults_and_sets_logger_none() {
        let engine = DownloadEngine::with_defaults().expect("default engine");
        assert_eq!(engine.config().max_concurrent_files, 3);
        assert!(engine.task_snapshot().is_empty());
        assert!(engine.pause_task(0).is_err()); // unknown task
    }

    #[test]
    fn dynamic_concurrency_updates_within_bounds() {
        let engine = DownloadEngine::with_defaults().expect("engine");
        engine.set_max_concurrent_files(8).expect("increase");
        assert_eq!(engine.config().max_concurrent_files, 8);
        engine.set_max_concurrent_files(2).expect("decrease");
        assert_eq!(engine.config().max_concurrent_files, 2);
        assert!(engine.set_max_concurrent_files(0).is_err());
        assert!(engine.set_max_concurrent_files(99).is_err());
    }
}
