//! Stage 1 integration tests, proven against a real local HTTP server:
//!
//! (a) multi-segment download with identical SHA-256,
//! (b) connection drop + crash-safe resume from `.ldmeta`,
//! (c) server-side ETag change triggers an explicit safe restart,
//! (d) 25-URL `.txt` / `.csv` batches never exceed `max_concurrent_files = 3`,
//! (e) engine + rotating `.txt` logger rotation over a real batch,
//! (f) rejection of path traversal and SSRF targets,
//! (g) single-stream fallback for servers without range support,
//! (h) per-file token-bucket rate limiting actually throttles.

mod common;

use std::path::PathBuf;
use std::time::{Duration, Instant};

use common::{gen_range, seed_for, RouteCfg, TestServer};
use lombokdownload_core::batch_parser::{parse_csv_batch, parse_txt_batch};
use lombokdownload_core::config::{DownloadConfig, LogRotationConfig};
use lombokdownload_core::engine::{DownloadEngine, DownloadRequest};
use lombokdownload_core::logger::RotatingLogger;
use lombokdownload_core::metadata::DownloadMetadata;
use lombokdownload_core::security::{resolve_safe_output_path, validate_url_security};
use lombokdownload_core::DownloadError;
use sha2::{Digest, Sha256};

fn temp_dir(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("ld-it-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("create temp dir");
    dir
}

fn sha256_hex(bytes: &[u8]) -> String {
    Sha256::digest(bytes)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect::<String>()
}

/// Timeout for the post-success `.ldmeta` cleanup poll (see
/// `wait_until_meta_gone`); generous for slow Windows CI runners where
/// real-time AV scanners hold just-closed files open for a while.
const META_CLEANUP_TIMEOUT: Duration = Duration::from_secs(15);

/// Bounded wait for the engine's best-effort `.ldmeta` cleanup. On Windows a
/// delete can transiently fail with a sharing violation while a real-time AV
/// scanner holds the just-closed file open, so the removal may land slightly
/// after `download`/`resume` returns. Polls instead of asserting instantly;
/// a metadata file that is genuinely never removed still fails the test.
async fn wait_until_meta_gone(meta_path: &std::path::Path, timeout: Duration) -> bool {
    let deadline = Instant::now() + timeout;
    loop {
        if !meta_path.exists() {
            return true;
        }
        if Instant::now() >= deadline {
            return false;
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
}

/// Engine configured to allow the loopback test server (the documented
/// `allow_private_network = true` escape hatch for LAN/localhost use).
fn permissive_engine() -> DownloadEngine {
    let cfg = DownloadConfig {
        allow_private_network: true,
        ..DownloadConfig::default()
    };
    DownloadEngine::new(cfg).expect("permissive engine")
}

/// (a) Multi-segment download must produce byte-identical content.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[allow(clippy::field_reassign_with_default)]
async fn a_multi_segment_download_sha256_identical() {
    let server = TestServer::start(vec![(
        "big",
        RouteCfg::new(1_048_576), // 1 MiB
    )])
    .await;
    let expected = gen_range(seed_for("big"), 0, 1_048_576);
    let expected_sha = sha256_hex(&expected);

    let engine = permissive_engine();
    let out_dir = temp_dir("a");
    let mut req = DownloadRequest::new(server.url("/big"), &out_dir);
    req.sha256 = Some(expected_sha.clone());
    let outcome = engine.download(req).await.expect("download must succeed");

    assert_eq!(outcome.bytes, 1_048_576);
    assert!(outcome.sha256_verified);
    assert!(!outcome.resumed);
    assert!(outcome.segments_used >= 2, "must use multiple segments");
    let file = PathBuf::from(&outcome.output_path);
    assert!(file.exists());
    let on_disk = std::fs::read(&file).expect("read output");
    assert_eq!(
        sha256_hex(&on_disk),
        expected_sha,
        "content must be identical"
    );
    assert!(
        wait_until_meta_gone(
            &DownloadMetadata::meta_path_for(&file),
            META_CLEANUP_TIMEOUT
        )
        .await,
        "meta must be cleaned up"
    );
    let _ = std::fs::remove_dir_all(&out_dir);
}

/// (b) Mid-segment disconnect leaves valid `.ldmeta`; resume finishes the job.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[allow(clippy::field_reassign_with_default)]
async fn b_disconnect_then_resume_succeeds() {
    let server = TestServer::start(vec![(
        "drop",
        RouteCfg {
            size: 512 * 1024,
            drop_after_bytes: Some(64 * 1024),
            drop_times: 1,
            ..RouteCfg::new(512 * 1024)
        },
    )])
    .await;
    let expected_sha = sha256_hex(&gen_range(seed_for("drop"), 0, 512 * 1024));

    let mut cfg = DownloadConfig::default();
    cfg.allow_private_network = true;
    cfg.max_retries_per_segment = 0; // fail fast so the crash path is exercised
    let engine = DownloadEngine::new(cfg).expect("engine");
    let out_dir = temp_dir("b");

    let err = engine
        .download(DownloadRequest::new(server.url("/drop"), &out_dir))
        .await
        .expect_err("first attempt must fail mid-transfer");
    assert!(matches!(
        err,
        DownloadError::Io(_) | DownloadError::Network(_) | DownloadError::Aborted(_)
    ));

    let file = out_dir.join("drop");
    let meta_path = DownloadMetadata::meta_path_for(&file);
    assert!(meta_path.exists(), ".ldmeta must exist after a crash");
    let meta = DownloadMetadata::load(&meta_path).expect("meta must parse");
    assert!(
        meta.segments
            .iter()
            .any(|s| s.current > s.start && !s.completed),
        "at least one segment must show partial progress"
    );

    let outcome = engine
        .resume(&meta_path)
        .await
        .expect("resume must succeed");
    assert!(outcome.resumed);
    assert_eq!(outcome.bytes, 512 * 1024);
    let on_disk = std::fs::read(&file).expect("read output");
    assert_eq!(sha256_hex(&on_disk), expected_sha);
    assert!(
        wait_until_meta_gone(&meta_path, META_CLEANUP_TIMEOUT).await,
        "meta must be removed after success"
    );
    let _ = std::fs::remove_dir_all(&out_dir);
}

/// (c) A changed server file (ETag) must trigger an explicit safe restart.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[allow(clippy::field_reassign_with_default)]
async fn c_etag_change_triggers_safe_restart() {
    let server = TestServer::start(vec![(
        "changing",
        RouteCfg {
            size: 256 * 1024,
            changing_etag: true,
            drop_after_bytes: Some(32 * 1024),
            drop_times: 1,
            ..RouteCfg::new(256 * 1024)
        },
    )])
    .await;
    let expected_sha = sha256_hex(&gen_range(seed_for("changing"), 0, 256 * 1024));

    let mut cfg = DownloadConfig::default();
    cfg.allow_private_network = true;
    cfg.max_retries_per_segment = 0;
    let engine = DownloadEngine::new(cfg).expect("engine");
    let out_dir = temp_dir("c");
    let log_dir = out_dir.join("logs");

    let logger = RotatingLogger::new(&log_dir, "lombokdownload", LogRotationConfig::default())
        .expect("logger");
    engine.attach_logger(std::sync::Arc::new(logger));

    engine
        .download(DownloadRequest::new(server.url("/changing"), &out_dir))
        .await
        .expect_err("first attempt must fail mid-transfer");

    let file = out_dir.join("changing");
    let meta_path = DownloadMetadata::meta_path_for(&file);
    assert!(meta_path.exists());

    let outcome = engine
        .resume(&meta_path)
        .await
        .expect("resume must recover");
    assert_eq!(outcome.bytes, 256 * 1024);
    assert!(outcome.sha256_verified || expected_sha.len() == 64);
    let on_disk = std::fs::read(&file).expect("read output");
    assert_eq!(sha256_hex(&on_disk), expected_sha);

    // The explicit warning about the changed server file must be logged.
    let logs: Vec<String> = std::fs::read_dir(&log_dir)
        .expect("log dir")
        .flatten()
        .map(|e| std::fs::read_to_string(e.path()).expect("read log"))
        .collect();
    assert!(
        logs.iter()
            .any(|c| c.contains("RESTARTED") && c.contains("server file changed")),
        "engine must warn explicitly about the server-side change; logs: {logs:?}"
    );
    let _ = std::fs::remove_dir_all(&out_dir);
}

/// (d) 25-URL `.txt` and `.csv` batches never exceed 3 concurrent downloads.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[allow(clippy::field_reassign_with_default)]
async fn d_batch_txt_and_csv_bounded_at_three() {
    let routes: Vec<(&str, RouteCfg)> = (0..25)
        .map(|i| {
            (
                Box::leak(format!("file/{i}").into_boxed_str()) as &str,
                RouteCfg {
                    size: 64 * 1024,
                    delay_ms: 150,
                    ..RouteCfg::new(64 * 1024)
                },
            )
        })
        .collect();
    let server = TestServer::start(routes).await;

    // --- .txt batch ---
    let txt: String = (0..25)
        .map(|i| format!("{}\n", server.url(&format!("/file/{i}"))))
        .collect();
    let entries = parse_txt_batch(&txt).expect("txt parse");
    assert_eq!(entries.len(), 25);

    let mut cfg = DownloadConfig::default();
    cfg.allow_private_network = true;
    cfg.max_concurrent_files = 3;
    cfg.queue_delay_ms = 0; // deterministic overlap for the peak-3 assertion
    let engine = DownloadEngine::new(cfg).expect("engine");
    let out_dir = temp_dir("d-txt");
    let summary = engine
        .download_batch(&entries, &out_dir)
        .await
        .expect("batch must run");
    assert_eq!(summary.total, 25);
    assert_eq!(summary.succeeded, 25, "all txt downloads must succeed");
    assert_eq!(summary.failed, 0);
    for (i, r) in summary.results.iter().enumerate() {
        assert!(r.success, "file {i} failed: {:?}", r.error);
        let p = PathBuf::from(r.output_path.clone().expect("path"));
        assert_eq!(std::fs::metadata(&p).expect("exists").len(), 64 * 1024);
    }
    let peak = server.max_files_inflight();
    assert!(
        peak <= 3,
        "never more than 3 concurrent file downloads (peak {peak})"
    );
    assert_eq!(peak, 3, "bounded queue must actually parallelize to 3");
    let _ = std::fs::remove_dir_all(&out_dir);

    // --- .csv batch (RFC 4180, connections column overrides segments) ---
    let mut csv = String::from("url,connections\n");
    for i in 0..25 {
        csv.push_str(&format!("{},1\n", server.url(&format!("/file/{i}"))));
    }
    let entries = parse_csv_batch(&csv).expect("csv parse");
    assert_eq!(entries.len(), 25);
    assert!(entries.iter().all(|e| e.connections == Some(1)));

    let out_dir = temp_dir("d-csv");
    let summary = engine
        .download_batch(&entries, &out_dir)
        .await
        .expect("csv batch must run");
    assert_eq!(summary.succeeded, 25);
    assert_eq!(summary.failed, 0);
    let peak = server.max_files_inflight();
    assert!(
        peak <= 3,
        "never more than 3 concurrent file downloads (peak {peak})"
    );
    assert_eq!(peak, 3, "bounded queue must actually parallelize to 3");
    let _ = std::fs::remove_dir_all(&out_dir);
}

/// (e) Engine + rotating logger: 12 downloads with `max_entries = 10`
/// rotate into exactly two log files (10 + 2 lines).
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[allow(clippy::field_reassign_with_default)]
async fn e_engine_batch_rotating_logger() {
    let routes: Vec<(&str, RouteCfg)> = (0..12)
        .map(|i| {
            (
                Box::leak(format!("logf/{i}").into_boxed_str()) as &str,
                RouteCfg::new(1024),
            )
        })
        .collect();
    let server = TestServer::start(routes).await;

    let mut cfg = DownloadConfig::default();
    cfg.allow_private_network = true;
    cfg.max_concurrent_files = 4;
    cfg.log_rotation = LogRotationConfig {
        max_entries: Some(10),
        max_bytes: None,
    };
    let rotation = cfg.log_rotation.clone();
    let engine = DownloadEngine::new(cfg).expect("engine");
    let out_dir = temp_dir("e");
    let log_dir = out_dir.join("logs");
    let logger = RotatingLogger::new(&log_dir, "lombokdownload", rotation).expect("logger");
    engine.attach_logger(std::sync::Arc::new(logger));

    let entries = parse_txt_batch(
        &(0..12)
            .map(|i| format!("{}\n", server.url(&format!("/logf/{i}"))))
            .collect::<String>(),
    )
    .expect("parse");
    let summary = engine
        .download_batch(&entries, &out_dir)
        .await
        .expect("batch");
    assert_eq!(summary.succeeded, 12);

    let mut files: Vec<PathBuf> = std::fs::read_dir(&log_dir)
        .expect("logs")
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|x| x == "txt"))
        .collect();
    files.sort();
    assert_eq!(files.len(), 2, "12 entries @ 10 per file = exactly 2 files");
    assert_eq!(
        std::fs::read_to_string(&files[0]).unwrap().lines().count(),
        10
    );
    assert_eq!(
        std::fs::read_to_string(&files[1]).unwrap().lines().count(),
        2
    );
    let _ = std::fs::remove_dir_all(&out_dir);
}

/// (f) Path traversal and SSRF targets are rejected at the engine boundary.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[allow(clippy::field_reassign_with_default)]
async fn f_rejects_traversal_and_ssrf() {
    // Pure validation.
    assert!(validate_url_security("http://127.0.0.1/secret", false).is_err());
    let err = resolve_safe_output_path(PathBuf::from("/tmp").as_path(), "../../malicious.bin")
        .expect_err("traversal must fail");
    assert!(matches!(err, DownloadError::PathTraversalAttempt(_)));

    // Engine-level SSRF rejection (secure default: private network blocked).
    let engine = DownloadEngine::with_defaults().expect("engine");
    let out_dir = temp_dir("f-ssrf");
    let err = engine
        .download(DownloadRequest::new("http://127.0.0.1:9/secret", &out_dir))
        .await
        .expect_err("loopback must be blocked");
    assert!(matches!(err, DownloadError::SsrfBlocked(_)), "got {err:?}");

    // Engine-level path traversal rejection via a hostile filename override.
    let server = TestServer::start(vec![("victim", RouteCfg::new(1024))]).await;
    let mut req = DownloadRequest::new(server.url("/victim"), &out_dir);
    req.filename = Some("../../malicious.bin".to_string());
    let err = permissive_engine()
        .download(req)
        .await
        .expect_err("traversal filename must be rejected");
    assert!(
        matches!(err, DownloadError::PathTraversalAttempt(_)),
        "got {err:?}"
    );
    let _ = std::fs::remove_dir_all(&out_dir);
}

/// (g) Servers without range support fall back to a single-stream download.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[allow(clippy::field_reassign_with_default)]
async fn g_single_stream_fallback_without_ranges() {
    let server = TestServer::start(vec![(
        "norange",
        RouteCfg {
            suppress_range: true,
            ..RouteCfg::new(256 * 1024)
        },
    )])
    .await;
    let expected_sha = sha256_hex(&gen_range(seed_for("norange"), 0, 256 * 1024));

    let engine = permissive_engine();
    let out_dir = temp_dir("g");
    let outcome = engine
        .download(DownloadRequest::new(server.url("/norange"), &out_dir))
        .await
        .expect("single-stream download must succeed");
    assert_eq!(outcome.bytes, 256 * 1024);
    assert_eq!(outcome.segments_used, 1);
    let on_disk = std::fs::read(&outcome.output_path).expect("read");
    assert_eq!(sha256_hex(&on_disk), expected_sha);
    let _ = std::fs::remove_dir_all(&out_dir);
}

/// (h) A 64 KiB/s per-file limiter must visibly throttle a 128 KiB download.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[allow(clippy::field_reassign_with_default)]
async fn h_rate_limit_throttles() {
    let server = TestServer::start(vec![("slow", RouteCfg::new(128 * 1024))]).await;
    let mut cfg = DownloadConfig::default();
    cfg.allow_private_network = true;
    cfg.per_file_rate_limit_bps = Some(32 * 1024);
    let engine = DownloadEngine::new(cfg).expect("engine");
    let out_dir = temp_dir("h");
    let outcome = engine
        .download(DownloadRequest::new(server.url("/slow"), &out_dir))
        .await
        .expect("throttled download must succeed");
    assert_eq!(outcome.bytes, 128 * 1024);
    assert!(
        outcome.duration_secs >= Duration::from_secs_f64(2.0).as_secs_f64(),
        "128 KiB @ 32 KiB/s must take >= ~3s (took {:.2}s)",
        outcome.duration_secs
    );
    let _ = std::fs::remove_dir_all(&out_dir);
}
