//! Stage 3 acceptance tests: 4-byte native-endian framing, the 1 MiB cap,
//! JSON-RPC dispatch, batch forwarding into the core engine, host-manifest
//! installation, and JSON validation of both extension manifests.

mod common;

use std::io::Cursor;
use std::path::PathBuf;
use std::process::{Command, Stdio};

use common::{RouteCfg, TestServer};
use lombokdownload_nmh::{read_message, write_message, FramingError, MAX_MESSAGE_BYTES};

fn temp_dir(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("ld-nmh-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("create temp dir");
    dir
}

fn frame(payload: &[u8]) -> Vec<u8> {
    let mut out = (payload.len() as u32).to_ne_bytes().to_vec();
    out.extend_from_slice(payload);
    out
}

/// Framing: exact roundtrip of several messages through one stream.
#[test]
fn framing_roundtrip_preserves_payloads() {
    let payloads: Vec<Vec<u8>> = vec![
        b"ping".to_vec(),
        vec![0u8; 4],
        "ünïcode ✓ json {} payload".as_bytes().to_vec(),
        vec![255u8; 10 * 1024],
    ];
    let mut buf = Vec::new();
    {
        // One cursor for the whole loop: writing resets nothing between
        // messages (a fresh Cursor would restart at offset 0).
        let mut cursor = Cursor::new(&mut buf);
        for p in &payloads {
            write_message(&mut cursor, p).expect("write");
        }
    }
    let mut reader = Cursor::new(buf);
    for (idx, p) in payloads.iter().enumerate() {
        let got = read_message(&mut reader).expect("read").expect("message");
        assert!(
            got == *p,
            "payload {idx}: got {} bytes (tail {:?}), want {} bytes (tail {:?})",
            got.len(),
            got.iter().rev().take(8).collect::<Vec<_>>(),
            p.len(),
            p.iter().rev().take(8).collect::<Vec<_>>(),
        );
    }
    assert!(read_message(&mut reader).expect("eof").is_none());
}

/// Framing: payloads beyond the 1 MiB limit are rejected.
#[test]
fn framing_rejects_oversized_messages() {
    let too_big = MAX_MESSAGE_BYTES + 1;
    let mut buf = (too_big as u32).to_ne_bytes().to_vec();
    buf.extend_from_slice(&[0u8; 64]);
    // ^ prefix claims too_big but only 64 bytes follow: rejection must happen
    //   before any body read.
    let err = read_message(&mut Cursor::new(buf)).expect_err("must reject");
    assert!(
        matches!(err, FramingError::Oversized(n) if n == too_big),
        "{err}"
    );
}

/// Dispatch: ping and get_status through a real HostState (no network).
#[test]
fn dispatch_ping_and_status() {
    let config = lombokdownload_core::config::DownloadConfig {
        allow_private_network: true,
        ..Default::default()
    };
    let state = lombokdownload_nmh::HostState::new(config, temp_dir("dispatch").join("out"), None)
        .expect("host state");
    let pong = lombokdownload_nmh::handle_message(
        &state,
        serde_json::json!({"requestId": 1, "method": "ping"}),
    );
    assert_eq!(pong["requestId"], 1);
    assert_eq!(pong["result"]["pong"], true);
    assert_eq!(pong["result"]["name"], "codinglombok.lombokdownload");

    let status = lombokdownload_nmh::handle_message(
        &state,
        serde_json::json!({"requestId": 2, "method": "get_status"}),
    );
    assert_eq!(status["result"]["tasks"], serde_json::json!([]));

    let unknown = lombokdownload_nmh::handle_message(
        &state,
        serde_json::json!({"requestId": 3, "method": "nope"}),
    );
    assert_eq!(unknown["error"]["code"], -32601);

    let paused = lombokdownload_nmh::handle_message(
        &state,
        serde_json::json!({"requestId": 4, "method": "pause_task", "params": {"id": 42}}),
    );
    assert_eq!(paused["error"]["code"], -32603, "unknown task rejected");
}

/// Dispatch: update_concurrency stays inside the safe range.
#[test]
fn dispatch_update_concurrency() {
    let state = lombokdownload_nmh::HostState::new(
        lombokdownload_core::config::DownloadConfig::default(),
        temp_dir("conc").join("out"),
        None,
    )
    .expect("host state");
    let res = lombokdownload_nmh::handle_message(
        &state,
        serde_json::json!({"requestId": 1, "method": "update_concurrency", "params": {"max": 6}}),
    );
    assert_eq!(res["result"]["max_concurrent_files"], 6);
    assert_eq!(state.engine.config().max_concurrent_files, 6);

    let bad = lombokdownload_nmh::handle_message(
        &state,
        serde_json::json!({"requestId": 2, "method": "update_concurrency", "params": {"max": 99}}),
    );
    assert_eq!(bad["error"]["code"], -32602);
}

/// Batch forwarding: enqueue_batch feeds the parsed file into the core
/// engine; tasks appear in get_status and finish against the test server.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn dispatch_enqueue_batch_reaches_core_engine() {
    let routes: Vec<(&str, RouteCfg)> = (0..3)
        .map(|i| {
            (
                Box::leak(format!("nmh/{i}").into_boxed_str()) as &str,
                RouteCfg::new(32 * 1024),
            )
        })
        .collect();
    let server = TestServer::start(routes).await;
    let dir = temp_dir("enqueue");
    let batch = dir.join("batch.txt");
    std::fs::write(
        &batch,
        (0..3)
            .map(|i| format!("{}\n", server.url(&format!("/nmh/{i}"))))
            .collect::<String>(),
    )
    .unwrap();

    let config = lombokdownload_core::config::DownloadConfig {
        allow_private_network: true,
        queue_delay_ms: 0,
        ..Default::default()
    };
    let state =
        lombokdownload_nmh::HostState::new(config, dir.join("out"), None).expect("host state");

    let resp = lombokdownload_nmh::handle_message(
        &state,
        serde_json::json!({"requestId": 7, "method": "enqueue_batch", "params": {"path": batch.display().to_string()}}),
    );
    assert_eq!(resp["result"]["queued"], 3, "{}", resp);
    assert_eq!(resp["result"]["from_file"], true);

    // Poll get_status until every task completed (bounded wait).
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(15);
    loop {
        let status = lombokdownload_nmh::handle_message(
            &state,
            serde_json::json!({"requestId": 8, "method": "get_status"}),
        );
        let tasks = status["result"]["tasks"].as_array().expect("tasks array");
        assert!(tasks.len() <= 3);
        if tasks.len() == 3 && tasks.iter().all(|t| t["status"] == "completed") {
            break;
        }
        assert!(
            std::time::Instant::now() < deadline,
            "tasks did not finish in time: {tasks:?}"
        );
        std::thread::sleep(std::time::Duration::from_millis(50));
    }
    for i in 0..3 {
        let f = dir.join("out").join(format!("{i}"));
        assert_eq!(std::fs::metadata(f).unwrap().len(), 32 * 1024);
    }
    // Drop the host's own runtime from a blocking thread: dropping a runtime
    // inside another runtime's worker panics.
    tokio::task::spawn_blocking(move || drop(state))
        .await
        .expect("drop host state");
}

/// Full process e2e: spawn the binary, speak framed JSON on its stdio.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn spawned_binary_speaks_framed_json() {
    use std::io::Write;
    let server = TestServer::start(vec![("single", RouteCfg::new(64 * 1024))]).await;
    let dir = temp_dir("spawn");
    let out_dir = dir.join("out");
    std::fs::create_dir_all(&out_dir).unwrap();

    let mut child = Command::new(env!("CARGO_BIN_EXE_lombokdownload-nmh"))
        .arg("run")
        .arg("--output-dir")
        .arg(out_dir.display().to_string())
        .arg("--allow-private-network")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .expect("spawn lombokdownload-nmh");

    let mut stdin = child.stdin.take().expect("stdin");
    let mut stdout = child.stdout.take().expect("stdout");

    // ping
    let req = serde_json::json!({"requestId": 1, "method": "ping"}).to_string();
    stdin.write_all(&frame(req.as_bytes())).unwrap();
    stdin.flush().unwrap();
    let pong = read_message(&mut stdout).expect("pong").expect("msg");
    let pong: serde_json::Value = serde_json::from_slice(&pong).unwrap();
    assert_eq!(pong["result"]["pong"], true, "{pong}");

    // enqueue_single + wait for completion via get_status
    let req = serde_json::json!({
        "requestId": 2,
        "method": "enqueue_single",
        "params": {"url": server.url("/single"), "filename": "single.bin"}
    })
    .to_string();
    stdin.write_all(&frame(req.as_bytes())).unwrap();
    stdin.flush().unwrap();
    let ack = read_message(&mut stdout).expect("ack").expect("msg");
    let ack: serde_json::Value = serde_json::from_slice(&ack).unwrap();
    assert_eq!(ack["result"]["queued"], 1, "{ack}");

    let req = serde_json::json!({"requestId": 3, "method": "get_status"}).to_string();
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(15);
    let mut completed = false;
    while std::time::Instant::now() < deadline {
        stdin.write_all(&frame(req.as_bytes())).unwrap();
        stdin.flush().unwrap();
        let status = read_message(&mut stdout).expect("status").expect("msg");
        let status: serde_json::Value = serde_json::from_slice(&status).unwrap();
        let tasks = status["result"]["tasks"]
            .as_array()
            .cloned()
            .unwrap_or_default();
        if tasks.iter().any(|t| t["status"] == "completed") {
            completed = true;
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(50));
    }
    assert!(completed, "single download never completed");
    let f = out_dir.join("single.bin");
    assert_eq!(std::fs::metadata(&f).unwrap().len(), 64 * 1024);

    // Clean EOF ends the run loop with exit code 0.
    drop(stdin);
    let status = child.wait().expect("wait");
    assert!(status.success(), "nmh exited with {status}");
}

/// `install` writes valid manifests honoring HOME. The manifest directory
/// layout differs per OS, so the expected count and paths are platform-aware
/// (this test used to hard-code the Linux layout and failed on Windows).
#[test]
fn install_writes_host_manifests() {
    let dir = temp_dir("install");
    let home = dir.join("home");
    std::fs::create_dir_all(&home).unwrap();
    let exe = dir.join("bin/lombokdownload-nmh");
    std::fs::create_dir_all(exe.parent().unwrap()).unwrap();
    std::fs::write(&exe, b"placeholder").unwrap();

    let chrome_id = "abcdefghijklmnopabcdefghijklmnop";
    let firefox_id = "lombokdownload@codinglombok.org";
    let written =
        lombokdownload_nmh::install_host_manifests(Some(chrome_id), Some(firefox_id), &exe, &home)
            .expect("install");

    #[cfg(windows)]
    {
        // Windows: one shared manifest directory per browser vendor plus an
        // HKCU registry value written by `reg add` (best-effort, no check).
        assert_eq!(
            written.len(),
            2,
            "chrome x1 + firefox x1 under AppData/Local/lombokdownload"
        );
        let manifest = home
            .join("AppData/Local/lombokdownload/NativeMessagingHosts")
            .join("codinglombok.lombokdownload.json");
        let m: serde_json::Value =
            serde_json::from_str(&std::fs::read_to_string(&manifest).unwrap()).unwrap();
        assert_eq!(m["name"], "codinglombok.lombokdownload");
        assert_eq!(m["type"], "stdio");
        assert_eq!(m["path"], exe.display().to_string());
    }

    #[cfg(target_os = "macos")]
    {
        assert_eq!(
            written.len(),
            2,
            "chrome x1 + firefox x1 under ~/Library/Application Support"
        );
        let chrome_manifest = home
            .join("Library/Application Support/Google/Chrome/NativeMessagingHosts")
            .join("codinglombok.lombokdownload.json");
        let m: serde_json::Value =
            serde_json::from_str(&std::fs::read_to_string(&chrome_manifest).unwrap()).unwrap();
        assert_eq!(m["name"], "codinglombok.lombokdownload");
        assert_eq!(m["type"], "stdio");
        assert_eq!(
            m["allowed_origins"][0],
            format!("chrome-extension://{chrome_id}/")
        );
        assert_eq!(m["path"], exe.display().to_string());
        let ff_manifest = home
            .join("Library/Application Support/Mozilla/NativeMessagingHosts")
            .join("codinglombok.lombokdownload.json");
        let m: serde_json::Value =
            serde_json::from_str(&std::fs::read_to_string(&ff_manifest).unwrap()).unwrap();
        assert_eq!(m["allowed_extensions"][0], firefox_id);
    }

    #[cfg(all(unix, not(target_os = "macos")))]
    {
        assert_eq!(
            written.len(),
            4,
            "chrome x3 (google-chrome/chromium/edge) + firefox x1"
        );
        // Verify content of one chrome manifest and the firefox one.
        let chrome_manifest = home
            .join(".config/google-chrome/NativeMessagingHosts")
            .join("codinglombok.lombokdownload.json");
        let m: serde_json::Value =
            serde_json::from_str(&std::fs::read_to_string(&chrome_manifest).unwrap()).unwrap();
        assert_eq!(m["name"], "codinglombok.lombokdownload");
        assert_eq!(m["type"], "stdio");
        assert_eq!(
            m["allowed_origins"][0],
            format!("chrome-extension://{chrome_id}/")
        );
        assert_eq!(m["path"], exe.display().to_string());

        let ff_manifest = home
            .join(".mozilla/native-messaging-hosts")
            .join("codinglombok.lombokdownload.json");
        let m: serde_json::Value =
            serde_json::from_str(&std::fs::read_to_string(&ff_manifest).unwrap()).unwrap();
        assert_eq!(m["allowed_extensions"][0], firefox_id);
    }
}

/// JSON validation of both extension manifests (Stage 3 gate).
#[test]
fn extension_manifests_are_valid_json() {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../extensions");
    let chromium: serde_json::Value = serde_json::from_str(
        &std::fs::read_to_string(root.join("chromium/manifest.json")).expect("chromium manifest"),
    )
    .expect("chromium manifest is valid JSON");
    let firefox: serde_json::Value = serde_json::from_str(
        &std::fs::read_to_string(root.join("firefox/manifest.json")).expect("firefox manifest"),
    )
    .expect("firefox manifest is valid JSON");

    assert_eq!(chromium["manifest_version"], 3, "Chromium must be MV3");
    assert_eq!(firefox["manifest_version"], 2, "Firefox ships MV2");
    for m in [&chromium, &firefox] {
        assert!(m["name"].as_str().is_some());
        assert!(m["version"].as_str().is_some());
        let perms = m["permissions"].as_array().expect("permissions");
        assert!(
            perms.iter().any(|p| p == "nativeMessaging"),
            "nativeMessaging permission required"
        );
        assert!(
            m["action"].is_object() || m["browser_action"].is_object(),
            "popup action required"
        );
    }
    assert!(chromium["background"]["service_worker"].is_string());
    assert!(firefox["background"]["scripts"].is_array());
    assert!(firefox["browser_specific_settings"]["gecko"]["id"].is_string());
}
