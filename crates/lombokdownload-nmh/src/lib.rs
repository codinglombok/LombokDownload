//! Native Messaging Host protocol and JSON-RPC dispatch for LombokDownload.
//!
//! Browser <-> host framing: every message is a 32-bit **native-endian**
//! length prefix followed by UTF-8 JSON on stdin/stdout. Both directions are
//! capped at [`MAX_MESSAGE_BYTES`] (1 MiB) exactly like Chrome's limit.

use std::io::{Read, Write};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

use serde_json::{json, Value};

use lombokdownload_core::batch_parser::{parse_csv_batch, parse_txt_batch};
use lombokdownload_core::config::{DownloadConfig, LogRotationConfig};
use lombokdownload_core::engine::DownloadEngine;
use lombokdownload_core::logger::RotatingLogger;

/// Hard cap for a single framed message in bytes (1 MiB, like Chrome).
pub const MAX_MESSAGE_BYTES: usize = 1_048_576;

/// Host name used in native-messaging manifests and by the extension port.
pub const HOST_NAME: &str = "codinglombok.lombokdownload";

/// Framing failure modes surfaced as errors.
#[derive(Debug)]
pub enum FramingError {
    /// The peer closed the stream before a length prefix was complete (EOF).
    CleanEof,
    /// The prefix announced more than [`MAX_MESSAGE_BYTES`].
    Oversized(usize),
    /// Underlying IO failure.
    Io(std::io::Error),
}

impl std::error::Error for FramingError {}

impl std::fmt::Display for FramingError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            FramingError::CleanEof => write!(f, "clean end of stream"),
            FramingError::Oversized(n) => {
                write!(
                    f,
                    "message of {n} bytes exceeds the {MAX_MESSAGE_BYTES} byte limit"
                )
            }
            FramingError::Io(e) => write!(f, "io error: {e}"),
        }
    }
}

/// Reads one length-prefixed message. Returns `Ok(None)` on a clean EOF with
/// no partial prefix; errors on oversized frames (before consuming the body).
pub fn read_message<R: Read>(reader: &mut R) -> Result<Option<Vec<u8>>, FramingError> {
    let mut prefix = [0u8; 4];
    let mut read = 0;
    while read < 4 {
        match reader.read(&mut prefix[read..]) {
            Ok(0) => {
                return if read == 0 {
                    Ok(None)
                } else {
                    Err(FramingError::Io(std::io::Error::new(
                        std::io::ErrorKind::UnexpectedEof,
                        "truncated length prefix",
                    )))
                };
            }
            Ok(n) => read += n,
            Err(e) if e.kind() == std::io::ErrorKind::Interrupted => continue,
            Err(e) => return Err(FramingError::Io(e)),
        }
    }
    let len = u32::from_ne_bytes(prefix) as usize;
    if len == 0 {
        return Ok(Some(Vec::new()));
    }
    if len > MAX_MESSAGE_BYTES {
        return Err(FramingError::Oversized(len));
    }
    let mut buf = vec![0u8; len];
    reader.read_exact(&mut buf).map_err(FramingError::Io)?;
    Ok(Some(buf))
}

/// Writes one length-prefixed message (native-endian length, UTF-8 payload).
pub fn write_message<W: Write>(writer: &mut W, msg: &[u8]) -> Result<(), FramingError> {
    if msg.len() > MAX_MESSAGE_BYTES {
        return Err(FramingError::Oversized(msg.len()));
    }
    writer
        .write_all(&(msg.len() as u32).to_ne_bytes())
        .and_then(|()| writer.write_all(msg))
        .and_then(|()| writer.flush())
        .map_err(FramingError::Io)
}

/// Mutable state shared by all handled requests.
pub struct HostState {
    /// Owns the worker threads; downloads are spawned onto it.
    pub rt: tokio::runtime::Runtime,
    pub engine: DownloadEngine,
    /// Where enqueued downloads are stored (CLI flag / `~/Downloads` default).
    pub output_dir: PathBuf,
    /// Set when stdin reached EOF so the run loop can stop spawning work.
    pub shutting_down: Arc<AtomicBool>,
}

impl HostState {
    /// Builds the host state from an already-validated config.
    pub fn new(
        config: DownloadConfig,
        output_dir: PathBuf,
        log_dir: Option<&std::path::Path>,
    ) -> Result<Self, lombokdownload_core::DownloadError> {
        let rt = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(2)
            .enable_all()
            .build()
            .map_err(|e| {
                lombokdownload_core::DownloadError::InvalidConfig(format!("tokio runtime: {e}"))
            })?;
        let engine = DownloadEngine::new(config)?;
        if let Some(dir) = log_dir {
            let rotation = LogRotationConfig {
                max_entries: Some(1000),
                max_bytes: Some(5_242_880),
            };
            let logger = RotatingLogger::new(dir, "lombokdownload", rotation)?;
            engine.attach_logger(Arc::new(logger));
        }
        Ok(Self {
            rt,
            engine,
            output_dir,
            shutting_down: Arc::new(AtomicBool::new(false)),
        })
    }
}

/// Dispatches one decoded request and returns the response object.
///
/// Request shape: `{"requestId": <u64>, "method": "...", "params": {...}}`.
/// Response shape: `{"requestId": ..., "result": ...}` or
/// `{"requestId": ..., "error": {"code": ..., "message": ...}}`.
pub fn handle_message(state: &HostState, request: Value) -> Value {
    let request_id = request
        .get("requestId")
        .and_then(Value::as_u64)
        .unwrap_or(0);
    let method = request.get("method").and_then(Value::as_str).unwrap_or("");
    let params = request
        .get("params")
        .cloned()
        .unwrap_or_else(|| Value::Object(serde_json::Map::new()));

    let outcome: Result<Value, (i64, String)> = match method {
        "ping" => Ok(json!({
            "pong": true,
            "name": HOST_NAME,
            "version": lombokdownload_core::VERSION,
        })),
        "enqueue_single" => enqueue(state, single_entry(&params), true),
        "enqueue_batch" => enqueue(state, batch_entries(&params), true),
        "get_status" => Ok(json!({
            "tasks": state.engine.task_snapshot(),
            "output_dir": state.output_dir.display().to_string(),
        })),
        "pause_task" => task_flag(state, &params, true),
        "resume_task" => task_flag(state, &params, false),
        "update_concurrency" => update_concurrency(state, &params),
        other => Err((
            -32601,
            format!("unknown method {other:?}; supported: ping, enqueue_single, enqueue_batch, get_status, pause_task, resume_task, update_concurrency"),
        )),
    };

    match outcome {
        Ok(result) => json!({ "requestId": request_id, "result": result }),
        Err((code, message)) => {
            json!({ "requestId": request_id, "error": { "code": code, "message": message } })
        }
    }
}

fn enqueue(
    state: &HostState,
    entries: Result<(Vec<lombokdownload_core::BatchEntry>, bool), String>,
    _respond_with_count: bool,
) -> Result<Value, (i64, String)> {
    let (entries, from_file) = entries.map_err(|msg| (-32602i64, msg))?;
    if entries.is_empty() {
        return Err((-32602, "no URLs to enqueue".into()));
    }
    let engine = state.engine.clone();
    let out_dir = state.output_dir.clone();
    let count = entries.len();
    let shutdown = state.shutting_down.clone();
    state.rt.spawn(async move {
        if shutdown.load(Ordering::SeqCst) {
            return;
        }
        let _ = engine.download_batch(&entries, &out_dir).await;
    });
    Ok(json!({
        "queued": count,
        "from_file": from_file,
        "note": "poll get_status for per-task progress; task ids are visible in the snapshot",
    }))
}

fn single_entry(params: &Value) -> Result<(Vec<lombokdownload_core::BatchEntry>, bool), String> {
    let url = params
        .get("url")
        .and_then(Value::as_str)
        .ok_or("enqueue_single requires params.url")?
        .to_string();
    let entry = lombokdownload_core::BatchEntry {
        url,
        filename: str_opt(params, "filename"),
        subdir: str_opt(params, "subdir"),
        sha256: str_opt(params, "sha256"),
        connections: params
            .get("connections")
            .and_then(Value::as_u64)
            .map(|v| v as usize),
        line_number: 0,
    };
    Ok((vec![entry], false))
}

fn batch_entries(params: &Value) -> Result<(Vec<lombokdownload_core::BatchEntry>, bool), String> {
    if let Some(urls) = params.get("urls").and_then(Value::as_array) {
        let entries = urls
            .iter()
            .filter_map(Value::as_str)
            .map(|u| lombokdownload_core::BatchEntry {
                url: u.to_string(),
                filename: None,
                subdir: None,
                sha256: None,
                connections: None,
                line_number: 0,
            })
            .collect::<Vec<_>>();
        return Ok((entries, false));
    }
    let path = params
        .get("path")
        .and_then(Value::as_str)
        .ok_or("enqueue_batch requires params.urls or params.path")?;
    let content =
        std::fs::read_to_string(path).map_err(|e| format!("cannot read batch file {path}: {e}"))?;
    let parsed = if path.to_ascii_lowercase().ends_with(".csv") {
        parse_csv_batch(&content)
    } else {
        parse_txt_batch(&content)
    }
    .map_err(|e| e.to_string())?;
    Ok((parsed, true))
}

fn str_opt(params: &Value, key: &str) -> Option<String> {
    params
        .get(key)
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
}

fn task_flag(state: &HostState, params: &Value, pause: bool) -> Result<Value, (i64, String)> {
    let id = params
        .get("id")
        .and_then(Value::as_u64)
        .ok_or((-32602, "task id required".to_string()))?;
    let res = if pause {
        state.engine.pause_task(id)
    } else {
        state.engine.resume_task(id)
    };
    res.map(|()| json!({ "id": id, "paused": pause }))
        .map_err(|e| (-32603, e.to_string()))
}

fn update_concurrency(state: &HostState, params: &Value) -> Result<Value, (i64, String)> {
    let max = params
        .get("max")
        .and_then(Value::as_u64)
        .ok_or((-32602, "params.max (1..=16) required".to_string()))? as usize;
    state
        .engine
        .set_max_concurrent_files(max)
        .map_err(|e| (-32602, e.to_string()))?;
    Ok(json!({ "max_concurrent_files": state.engine.config().max_concurrent_files }))
}

/// Writes the native-messaging host manifest(s) for the given extension IDs.
///
/// Linux/macOS: JSON manifests under the standard per-browser directories
/// derived from `$HOME`. Windows: manifest next to the executable plus an
/// `HKCU` registry value pointing at it (executed via `reg add`).
pub fn install_host_manifests(
    chrome_id: Option<&str>,
    firefox_id: Option<&str>,
    host_exe: &std::path::Path,
    home: &std::path::Path,
) -> Result<Vec<PathBuf>, lombokdownload_core::DownloadError> {
    let mut written = Vec::new();
    if let Some(id) = chrome_id {
        let manifest = json!({
            "name": HOST_NAME,
            "description": "LombokDownload Native Messaging Host",
            "path": host_exe.display().to_string(),
            "type": "stdio",
            "allowed_origins": [format!("chrome-extension://{id}/")],
        });
        for dir in chrome_manifest_dirs(home) {
            let p = dir.join(format!("{HOST_NAME}.json"));
            write_manifest(&p, &manifest)?;
            written.push(p);
        }
    }
    if let Some(id) = firefox_id {
        let manifest = json!({
            "name": HOST_NAME,
            "description": "LombokDownload Native Messaging Host",
            "path": host_exe.display().to_string(),
            "type": "stdio",
            "allowed_extensions": [id],
        });
        for dir in firefox_manifest_dirs(home) {
            let p = dir.join(format!("{HOST_NAME}.json"));
            write_manifest(&p, &manifest)?;
            written.push(p);
        }
    }
    #[cfg(windows)]
    register_windows(chrome_id, firefox_id)?;
    Ok(written)
}

fn write_manifest(
    path: &std::path::Path,
    manifest: &Value,
) -> Result<(), lombokdownload_core::DownloadError> {
    std::fs::create_dir_all(path.parent().ok_or_else(|| {
        lombokdownload_core::DownloadError::InvalidConfig(format!(
            "manifest path has no parent: {}",
            path.display()
        ))
    })?)?;
    std::fs::write(path, serde_json::to_vec_pretty(manifest)?)
        .map_err(lombokdownload_core::DownloadError::Io)
}

/// Resolves the user home directory (public so callers/tests can reuse it).
pub fn home_dir() -> PathBuf {
    #[cfg(unix)]
    {
        PathBuf::from(std::env::var("HOME").unwrap_or_else(|_| "/tmp".to_string()))
    }
    #[cfg(windows)]
    {
        PathBuf::from(std::env::var("USERPROFILE").unwrap_or_else(|_| "C:\\Temp".to_string()))
    }
}

fn chrome_manifest_dirs(home: &std::path::Path) -> Vec<PathBuf> {
    #[cfg(target_os = "macos")]
    {
        vec![home.join("Library/Application Support/Google/Chrome/NativeMessagingHosts")]
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        vec![
            home.join(".config/google-chrome/NativeMessagingHosts"),
            home.join(".config/chromium/NativeMessagingHosts"),
            home.join(".config/microsoft-edge/NativeMessagingHosts"),
        ]
    }
    #[cfg(windows)]
    {
        vec![home.join("AppData/Local/lombokdownload/NativeMessagingHosts")]
    }
}

fn firefox_manifest_dirs(home: &std::path::Path) -> Vec<PathBuf> {
    #[cfg(target_os = "macos")]
    {
        vec![home.join("Library/Application Support/Mozilla/NativeMessagingHosts")]
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        vec![home.join(".mozilla/native-messaging-hosts")]
    }
    #[cfg(windows)]
    {
        vec![home.join("AppData/Local/lombokdownload/NativeMessagingHosts")]
    }
}

#[cfg(windows)]
fn register_windows(
    chrome_id: Option<&str>,
    firefox_id: Option<&str>,
) -> Result<(), lombokdownload_core::DownloadError> {
    for (key_root, id) in [
        (r"Software\Google\Chrome\NativeMessagingHosts", chrome_id),
        (r"Software\Mozilla\NativeMessagingHosts", firefox_id),
    ] {
        let Some(id) = id else { continue };
        let manifest_path = home_dir()
            .join("AppData/Local/lombokdownload/NativeMessagingHosts")
            .join(format!("{HOST_NAME}.json"));
        let key = format!(r"HKCU\{key_root}\{HOST_NAME}");
        std::process::Command::new("reg")
            .args([
                "add",
                &key,
                "/ve",
                "/t",
                "REG_SZ",
                "/d",
                &manifest_path.display().to_string(),
                "/f",
            ])
            .status()
            .map_err(lombokdownload_core::DownloadError::Io)?;
        let _ = id;
    }
    Ok(())
}
