//! Shared test helper: a minimal deterministic HTTP/1.1 server built on a
//! raw `tokio` TCP listener so tests fully control Range handling, ETag
//! validation and abrupt connection drops (simulating disconnects).

#![allow(dead_code)]

use std::collections::{HashMap, HashSet};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use tokio::time::{timeout, Duration};

/// Behavior of one route served by the test server.
#[derive(Clone)]
pub struct RouteCfg {
    /// Total body size in bytes.
    pub size: u64,
    /// Fixed ETag (`None` → `"stable"`).
    pub etag: Option<String>,
    /// Every request reports a different ETag (simulates server-side change).
    pub changing_etag: bool,
    /// Artificial delay before serving the body (forces overlap).
    pub delay_ms: u64,
    /// Close the connection abruptly after this many body bytes.
    pub drop_after_bytes: Option<u64>,
    /// How many connections are dropped this way (then it serves normally).
    pub drop_times: u32,
    /// Serve without `Accept-Ranges` and ignore `Range` (200 full).
    pub suppress_range: bool,
}

impl RouteCfg {
    pub fn new(size: u64) -> Self {
        Self {
            size,
            etag: None,
            changing_etag: false,
            delay_ms: 0,
            drop_after_bytes: None,
            drop_times: 0,
            suppress_range: false,
        }
    }
}

#[derive(Clone)]
pub struct TestServerState {
    /// Live count of open GET bodies on `/file/*`.
    pub get_inflight: Arc<AtomicUsize>,
    /// High-water mark ever reached by `get_inflight`.
    pub max_get_inflight: Arc<AtomicUsize>,
    /// Distinct `/file/*` paths with an open GET body right now.
    pub files_inflight: Arc<Mutex<HashSet<String>>>,
    /// High-water mark of distinct concurrently-downloaded files.
    pub max_files_inflight: Arc<AtomicUsize>,
    pub etag_counter: Arc<AtomicUsize>,
    pub drop_remaining: Arc<Mutex<HashMap<String, u32>>>,
    pub routes: Arc<HashMap<String, RouteCfg>>,
}

pub struct TestServer {
    pub host_port: String,
    state: TestServerState,
}

/// Deterministic body byte for offset `i` of a route seeded by `seed`.
pub fn gen_byte(seed: u8, i: u64) -> u8 {
    ((i.wrapping_mul(31).wrapping_add(u64::from(seed))) % 251) as u8
}

/// Expected content of `range` bytes of a route with the given seed.
pub fn gen_range(seed: u8, start: u64, len: u64) -> Vec<u8> {
    (start..start + len).map(|i| gen_byte(seed, i)).collect()
}

pub fn seed_for(path: &str) -> u8 {
    path.bytes().fold(0u8, |acc, b| acc.wrapping_add(b))
}

impl TestServer {
    /// Binds `127.0.0.1:0` and serves the given routes until the process
    /// exits.
    pub async fn start(routes: Vec<(&str, RouteCfg)>) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind");
        let addr = listener.local_addr().expect("addr");
        let map: HashMap<String, RouteCfg> = routes
            .into_iter()
            .map(|(p, c)| (p.trim_start_matches('/').to_string(), c))
            .collect();
        let state = TestServerState {
            get_inflight: Arc::new(AtomicUsize::new(0)),
            max_get_inflight: Arc::new(AtomicUsize::new(0)),
            files_inflight: Arc::new(Mutex::new(HashSet::new())),
            max_files_inflight: Arc::new(AtomicUsize::new(0)),
            etag_counter: Arc::new(AtomicUsize::new(0)),
            drop_remaining: Arc::new(Mutex::new(
                map.iter().map(|(p, c)| (p.clone(), c.drop_times)).collect(),
            )),
            routes: Arc::new(map),
        };
        let accept_loop_state = state.clone();
        tokio::spawn(async move {
            loop {
                let (stream, _) = match listener.accept().await {
                    Ok(x) => x,
                    Err(_) => return,
                };
                let st = accept_loop_state.clone();
                tokio::spawn(async move {
                    handle_conn(stream, st).await;
                });
            }
        });
        Self {
            host_port: addr.to_string(),
            state,
        }
    }

    /// Absolute URL for a route path (`/big` etc.).
    pub fn url(&self, path: &str) -> String {
        format!("http://{}{}", self.host_port, path)
    }

    /// Highest number of concurrently open GET bodies ever observed on
    /// `/file/*` routes (request-level, informative).
    pub fn max_get_inflight(&self) -> usize {
        self.state.max_get_inflight.load(Ordering::SeqCst)
    }

    /// Highest number of **distinct files** served concurrently on `/file/*`
    /// routes — the file-level concurrency the `max_concurrent_files` gate
    /// bounds (a file with 4 parallel segments still counts as 1).
    pub fn max_files_inflight(&self) -> usize {
        self.state.max_files_inflight.load(Ordering::SeqCst)
    }
}

struct Request {
    method: String,
    path: String,
    headers: HashMap<String, String>,
}

async fn read_request(stream: &mut TcpStream) -> Option<Request> {
    let mut buf = Vec::with_capacity(1024);
    let mut byte = [0u8; 1];
    // Read until CRLFCRLF (bounded, with timeout).
    loop {
        let n = timeout(Duration::from_secs(10), stream.read(&mut byte))
            .await
            .ok()?
            .ok()?;
        if n == 0 {
            return None;
        }
        buf.push(byte[0]);
        if buf.ends_with(b"\r\n\r\n") {
            break;
        }
        if buf.len() > 16 * 1024 {
            return None;
        }
    }
    let head = String::from_utf8_lossy(&buf).into_owned();
    let mut lines = head.split("\r\n");
    let request_line = lines.next()?;
    let mut parts = request_line.split_whitespace();
    let method = parts.next()?.to_string();
    let path = parts.next()?.to_string();
    let mut headers = HashMap::new();
    for line in lines {
        if let Some((k, v)) = line.split_once(':') {
            headers.insert(k.trim().to_ascii_lowercase(), v.trim().to_string());
        }
    }
    Some(Request {
        method,
        path,
        headers,
    })
}

async fn handle_conn(mut stream: TcpStream, state: TestServerState) {
    let req = match read_request(&mut stream).await {
        Some(r) => r,
        None => return,
    };
    let path = req.path.trim_start_matches('/');
    let path_no_query = path.split('?').next().unwrap_or("").to_string();
    let Some(cfg) = state.routes.get(&path_no_query) else {
        let _ = stream
            .write_all(b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n")
            .await;
        let _ = stream.flush().await;
        return;
    };

    let etag = if cfg.changing_etag {
        let n = state.etag_counter.fetch_add(1, Ordering::SeqCst);
        format!("\"gen{n}\"")
    } else {
        cfg.etag.clone().unwrap_or_else(|| "\"stable\"".to_string())
    };

    let count_inflight = req.method == "GET" && path_no_query.starts_with("file/");
    if count_inflight {
        let now = state.get_inflight.fetch_add(1, Ordering::SeqCst) + 1;
        state.max_get_inflight.fetch_max(now, Ordering::SeqCst);
        let distinct = {
            let mut set = state.files_inflight.lock().expect("file set");
            set.insert(path_no_query.clone());
            set.len()
        };
        state
            .max_files_inflight
            .fetch_max(distinct, Ordering::SeqCst);
    }
    let result = serve_request(&mut stream, &req, cfg, &etag, &state, &path_no_query).await;
    if count_inflight {
        state.get_inflight.fetch_sub(1, Ordering::SeqCst);
        state
            .files_inflight
            .lock()
            .expect("file set")
            .remove(&path_no_query);
    }
    let drop_connection = matches!(result, Ok(true));
    if drop_connection {
        // Dropping the owned stream without shutdown simulates a
        // mid-transfer connection loss for resume testing.
        return;
    }
    let _ = stream.shutdown().await;
}

async fn serve_request(
    stream: &mut TcpStream,
    req: &Request,
    cfg: &RouteCfg,
    etag: &str,
    state: &TestServerState,
    path: &str,
) -> std::io::Result<bool> {
    if req.method == "HEAD" {
        let accept_ranges = if cfg.suppress_range {
            String::new()
        } else {
            "Accept-Ranges: bytes\r\n".to_string()
        };
        let head = format!(
            "HTTP/1.1 200 OK\r\nContent-Type: application/octet-stream\r\nContent-Length: {}\r\n{accept_ranges}ETag: {etag}\r\nConnection: close\r\n\r\n",
            cfg.size
        );
        stream.write_all(head.as_bytes()).await?;
        stream.flush().await?;
        return Ok(false);
    }

    // Determine the requested range and whether If-Range validates.
    let range_header = req.headers.get("range").cloned();
    let if_range = req.headers.get("if-range").cloned();
    let if_range_valid = match &if_range {
        Some(v) => v == etag,
        None => true,
    };

    let parsed_range = range_header.as_deref().and_then(|v| {
        let rest = v.strip_prefix("bytes=")?;
        let (a, b) = rest.split_once('-')?;
        let a = a.trim().parse::<u64>().ok()?;
        let b = if b.trim().is_empty() {
            None
        } else {
            b.trim().parse::<u64>().ok()
        };
        Some((a, b))
    });

    let seed = seed_for(path);
    let (status_line, extra_headers, body, drop_now) = if cfg.suppress_range {
        // Full-body response, Range ignored entirely.
        let body = gen_range(seed, 0, cfg.size);
        ("HTTP/1.1 200 OK".to_string(), String::new(), body, false)
    } else if let Some((a, b)) = parsed_range.filter(|_| if_range_valid) {
        let end = b.map(|b| b.min(cfg.size - 1)).unwrap_or(cfg.size - 1);
        if a >= cfg.size || a > end {
            let body = gen_range(seed, 0, cfg.size);
            ("HTTP/1.1 200 OK".to_string(), String::new(), body, false)
        } else {
            let len = end - a + 1;
            let body = gen_range(seed, a, len);
            let drop = should_drop(state, path, cfg);
            (
                "HTTP/1.1 206 Partial Content".to_string(),
                format!("Content-Range: bytes {a}-{end}/{}\r\n", cfg.size),
                body,
                drop,
            )
        }
    } else {
        let body = gen_range(seed, 0, cfg.size);
        let drop = should_drop(state, path, cfg);
        ("HTTP/1.1 200 OK".to_string(), String::new(), body, drop)
    };

    if cfg.delay_ms > 0 {
        tokio::time::sleep(Duration::from_millis(cfg.delay_ms)).await;
    }

    let head = format!(
        "{status_line}\r\nContent-Type: application/octet-stream\r\nContent-Length: {}\r\n{}ETag: {etag}\r\nAccept-Ranges: bytes\r\nConnection: close\r\n\r\n",
        body.len(),
        extra_headers
    );
    stream.write_all(head.as_bytes()).await?;

    if drop_now {
        // Write only the first `drop_after_bytes` of the body, then drop the
        // connection abruptly: the client sees a truncated response.
        let cut = (cfg.drop_after_bytes.unwrap_or(0) as usize).min(body.len());
        stream.write_all(&body[..cut]).await?;
        stream.flush().await?;
        // Signal the caller to drop the owned stream abruptly (no graceful
        // shutdown): the client sees a truncated response body.
        return Ok(true);
    }
    stream.write_all(&body).await?;
    stream.flush().await?;
    Ok(false)
}

/// Returns `true` when this connection should be dropped mid-body.
fn should_drop(state: &TestServerState, path: &str, cfg: &RouteCfg) -> bool {
    if cfg.drop_after_bytes.is_none() || cfg.drop_times == 0 {
        return false;
    }
    let mut remaining = state.drop_remaining.lock().expect("drop map");
    let left = remaining.get_mut(path).map(|v| {
        if *v > 0 {
            *v -= 1;
            true
        } else {
            false
        }
    });
    left.unwrap_or(false)
}
