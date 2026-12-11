//! End-to-end CLI tests: the real binary is spawned against a local test
//! HTTP server and must download batches to a temp directory with the
//! rotating log active (Stage 2 acceptance gate).

mod common;

use std::path::PathBuf;
use std::process::Command;

use common::{gen_range, seed_for, RouteCfg, TestServer};

fn temp_dir(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("ld-cli-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("create temp dir");
    dir
}

fn binary() -> &'static str {
    env!("CARGO_BIN_EXE_lombokdownload")
}

fn run_cli(args: &[&str]) -> (i32, String) {
    let out = Command::new(binary())
        .args(args)
        .output()
        .expect("spawn lombokdownload binary");
    let text = format!(
        "--- stdout ---\n{}\n--- stderr ---\n{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    (out.status.code().unwrap_or(-1), text)
}

/// `get` downloads a file; `verify` then confirms the SHA-256.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn cli_get_then_verify() {
    let server = TestServer::start(vec![(
        "cli",
        RouteCfg {
            suppress_range: true, // python-style server: no ranges
            ..RouteCfg::new(256 * 1024)
        },
    )])
    .await;
    let expected = gen_range(seed_for("cli"), 0, 256 * 1024);
    use sha2::{Digest, Sha256};
    let sha = Sha256::digest(&expected)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect::<String>();

    let out_dir = temp_dir("get");
    let (rc, text) = run_cli(&[
        "get",
        &server.url("/cli"),
        "-o",
        out_dir.to_str().unwrap(),
        "--allow-private-network",
    ]);
    assert_eq!(rc, 0, "get must succeed\n{text}");
    let file = out_dir.join("cli");
    assert_eq!(std::fs::metadata(&file).unwrap().len(), 256 * 1024);

    let (rc, text) = run_cli(&["verify", file.to_str().unwrap(), "--sha256", &sha]);
    assert_eq!(rc, 0, "verify must pass\n{text}");
    let (rc, _) = run_cli(&[
        "verify",
        file.to_str().unwrap(),
        "--sha256",
        &"0".repeat(64),
    ]);
    assert_ne!(rc, 0, "verify must fail on a wrong digest");
    let _ = std::fs::remove_dir_all(&out_dir);
}

/// `batch` on a .txt file downloads everything and rotates the log.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn cli_batch_txt_with_log_rotation() {
    let routes: Vec<(&str, RouteCfg)> = (0..6)
        .map(|i| {
            (
                Box::leak(format!("bt/{i}").into_boxed_str()) as &str,
                RouteCfg::new(64 * 1024),
            )
        })
        .collect();
    let server = TestServer::start(routes).await;

    let out_dir = temp_dir("batch-txt");
    let log_dir = out_dir.join("logs");
    let batch_path = out_dir.join("batch.txt");
    std::fs::write(
        &batch_path,
        (0..6)
            .map(|i| format!("{}\n", server.url(&format!("/bt/{i}"))))
            .collect::<String>(),
    )
    .unwrap();

    let (rc, text) = run_cli(&[
        "batch",
        batch_path.to_str().unwrap(),
        "-o",
        out_dir.to_str().unwrap(),
        "--concurrent-files",
        "2",
        "--segments",
        "1",
        "--log-dir",
        log_dir.to_str().unwrap(),
        "--log-max-entries",
        "4",
        "--allow-private-network",
    ]);
    assert_eq!(rc, 0, "batch must succeed\n{text}");
    assert!(
        text.contains("6 succeeded, 0 failed"),
        "summary missing\n{text}"
    );

    for i in 0..6 {
        // The engine derives the file name from the URL basename ("/bt/0" -> "0").
        let f = out_dir.join(format!("{i}"));
        assert_eq!(std::fs::metadata(&f).unwrap().len(), 64 * 1024, "file {i}");
    }
    // 6 SUCCESS entries with max_entries = 4 -> exactly 2 rotated files.
    let mut logs: Vec<PathBuf> = std::fs::read_dir(&log_dir)
        .expect("log dir")
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|e| e == "txt"))
        .collect();
    logs.sort();
    assert_eq!(logs.len(), 2, "log must rotate into 2 files");
    assert_eq!(
        std::fs::read_to_string(&logs[0]).unwrap().lines().count(),
        4
    );
    assert_eq!(
        std::fs::read_to_string(&logs[1]).unwrap().lines().count(),
        2
    );
    let _ = std::fs::remove_dir_all(&out_dir);
}

/// `batch` on a .csv file honors the connections column.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn cli_batch_csv() {
    let routes: Vec<(&str, RouteCfg)> = (0..3)
        .map(|i| {
            (
                Box::leak(format!("bc/{i}").into_boxed_str()) as &str,
                RouteCfg::new(32 * 1024),
            )
        })
        .collect();
    let server = TestServer::start(routes).await;

    let out_dir = temp_dir("batch-csv");
    let batch_path = out_dir.join("batch.csv");
    std::fs::write(
        &batch_path,
        format!(
            "url,filename,connections\n{},custom-a.bin,1\n{},,1\n{},custom-c.bin,2\n",
            server.url("/bc/0"),
            server.url("/bc/1"),
            server.url("/bc/2")
        ),
    )
    .unwrap();

    let (rc, text) = run_cli(&[
        "batch",
        batch_path.to_str().unwrap(),
        "-o",
        out_dir.to_str().unwrap(),
        "--concurrent-files",
        "3",
        "--allow-private-network",
    ]);
    assert_eq!(rc, 0, "csv batch must succeed\n{text}");
    assert!(
        out_dir.join("custom-a.bin").exists(),
        "filename column honored"
    );
    assert!(out_dir.join("1").exists(), "url basename fallback");
    assert!(out_dir.join("custom-c.bin").exists());
    let _ = std::fs::remove_dir_all(&out_dir);
}

/// `resume` continues an interrupted download recorded in an .ldmeta file.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn cli_resume_after_interrupted_download() {
    // Simulate a crash: write a partial .ldmeta by hand for /rt (1 MiB file,
    // 4 segments, segment 0 half done).
    let server = TestServer::start(vec![("rt", RouteCfg::new(1024 * 1024))]).await;
    let out_dir = temp_dir("resume");
    let target = out_dir.join("rt");
    // Preallocate the file like the engine does.
    std::fs::File::create(&target)
        .unwrap()
        .set_len(1024 * 1024)
        .unwrap();
    let meta = serde_json::json!({
        "version": 1,
        "url": server.url("/rt"),
        "etag": null,
        "last_modified": null,
        "total_size": 1_048_576,
        "output_path": target.display().to_string(),
        "sha256": null,
        "segments": [
            {"index": 0, "start": 0, "current": 131_072, "end": 262_143, "completed": false},
            {"index": 1, "start": 262_144, "current": 262_144, "end": 524_287, "completed": false},
            {"index": 2, "start": 524_288, "current": 524_288, "end": 786_431, "completed": false},
            {"index": 3, "start": 786_432, "current": 786_432, "end": 1_048_575, "completed": false}
        ],
        "used_range": true,
        "created_at": "2026-12-11T00:00:00Z",
        "updated_at": "2026-12-11T00:00:00Z"
    });
    std::fs::write(
        out_dir.join("rt.ldmeta"),
        serde_json::to_string_pretty(&meta).unwrap(),
    )
    .unwrap();

    let (rc, text) = run_cli(&[
        "resume",
        out_dir.join("rt.ldmeta").to_str().unwrap(),
        "--allow-private-network",
    ]);
    assert_eq!(rc, 0, "resume must succeed\n{text}");
    assert_eq!(std::fs::metadata(&target).unwrap().len(), 1_048_576);
    // The engine deletes the meta file on success.
    assert!(!out_dir.join("rt.ldmeta").exists());
    let _ = std::fs::remove_dir_all(&out_dir);
}
