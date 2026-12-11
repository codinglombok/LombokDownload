//! `lombokdownload` CLI — multi-OS command line front end for the
//! `lombokdownload-core` engine.
//!
//! Subcommands:
//! * `get <URL> -o <DIR> [--connections N] [--rate-limit 5MB] ...`
//! * `batch <FILE.csv|FILE.txt> -o <DIR> --log-dir ... --log-max-entries ...`
//! * `resume <FILE.ldmeta>`
//! * `verify <FILE> --sha256 <HASH>`

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;
use tokio::io::{AsyncReadExt, AsyncSeekExt};

use anyhow::{anyhow, Context, Result};
use clap::{Parser, Subcommand};
use indicatif::{MultiProgress, ProgressBar, ProgressStyle};
use sha2::{Digest, Sha256};

use lombokdownload_core::batch_parser::{parse_csv_batch, parse_txt_batch};
use lombokdownload_core::config::{DownloadConfig, LogRotationConfig};
use lombokdownload_core::engine::{DownloadEngine, DownloadRequest, TaskStatus};
use lombokdownload_core::logger::RotatingLogger;

#[derive(Parser)]
#[command(
    name = "lombokdownload",
    version = lombokdownload_core::VERSION,
    about = "Multi-segment HTTP download accelerator with crash-safe resume",
    after_help = "Rate limits accept 5MB, 512KiB or plain bytes per second."
)]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// Download a single URL with parallel byte segments.
    Get {
        /// URL to download (http/https only).
        url: String,
        /// Output directory (created on demand).
        #[arg(short, long)]
        output: PathBuf,
        /// Parallel byte segments for this file (1..=32).
        #[arg(long)]
        connections: Option<usize>,
        /// Global rate limit, e.g. 5MB or 500KiB (bytes/second).
        #[arg(long)]
        rate_limit: Option<String>,
        /// Optional SHA-256 the finished file must match.
        #[arg(long)]
        sha256: Option<String>,
        /// Explicit file name override.
        #[arg(long)]
        filename: Option<String>,
        /// Allow loopback/private targets (for LANs and local testing).
        #[arg(long, default_value_t = false)]
        allow_private_network: bool,
    },
    /// Download every entry of a .txt/.csv batch with bounded concurrency.
    Batch {
        /// Batch file (.csv with url,filename,subdir,sha256,connections or
        /// .txt with one URL per line).
        file: PathBuf,
        /// Output directory (created on demand).
        #[arg(short, long)]
        output: PathBuf,
        /// Maximum number of files downloaded concurrently (1..=16).
        #[arg(long)]
        concurrent_files: Option<usize>,
        /// Parallel segments per file (1..=32).
        #[arg(long)]
        segments: Option<usize>,
        /// Global rate limit, e.g. 5MB (bytes/second).
        #[arg(long)]
        rate_limit: Option<String>,
        /// Directory for the rotating `.txt` activity log.
        #[arg(long)]
        log_dir: Option<PathBuf>,
        /// Rotate the log after this many entries (e.g. 1000).
        #[arg(long)]
        log_max_entries: Option<usize>,
        /// Rotate the log when a file reaches this size in bytes (e.g. 5242880).
        #[arg(long)]
        log_max_bytes: Option<u64>,
        /// Allow loopback/private targets (for LANs and local testing).
        #[arg(long, default_value_t = false)]
        allow_private_network: bool,
    },
    /// Resume a download from its .ldmeta state file.
    Resume {
        /// Path to the .ldmeta file (the downloaded file sits next to it).
        meta: PathBuf,
        /// Allow loopback/private targets (for LANs and local testing).
        #[arg(long, default_value_t = false)]
        allow_private_network: bool,
    },
    /// Verify a file against a SHA-256 digest.
    Verify {
        /// File to hash.
        file: PathBuf,
        /// Expected SHA-256 (64 hex characters).
        #[arg(long)]
        sha256: String,
    },
}

/// Parses `5MB`, `512KiB`, `1G`, `1024` into bytes/second.
fn parse_rate_limit(s: &str) -> Result<u64> {
    let trimmed = s.trim().replace('_', "");
    let (digits, unit): (String, String) = {
        let idx = trimmed
            .find(|c: char| c.is_ascii_alphabetic())
            .unwrap_or(trimmed.len());
        (
            trimmed[..idx].to_string(),
            trimmed[idx..].to_ascii_uppercase(),
        )
    };
    let value: u64 = digits
        .trim()
        .parse()
        .with_context(|| format!("invalid rate limit {s:?}"))?;
    let multiplier = match unit.as_str() {
        "" | "B" | "BPS" => 1,
        "KB" => 1_000,
        "MB" => 1_000_000,
        "GB" => 1_000_000_000,
        "TB" => 1_000_000_000_000,
        "KIB" => 1024,
        "MIB" => 1024 * 1024,
        "GIB" => 1024 * 1024 * 1024,
        "TIB" => 1024u64 * 1024 * 1024 * 1024,
        other => return Err(anyhow!("unknown rate unit {other:?} in {s:?}")),
    };
    Ok(value.saturating_mul(multiplier))
}

fn base_config(rate_limit: Option<String>, allow_private_network: bool) -> Result<DownloadConfig> {
    Ok(DownloadConfig {
        allow_private_network,
        global_rate_limit_bps: rate_limit.as_deref().map(parse_rate_limit).transpose()?,
        ..DownloadConfig::default()
    })
}

async fn poll_until_done(
    engine: &DownloadEngine,
    multi: &MultiProgress,
    start_id: u64,
) -> Result<()> {
    let mut bars: HashMap<u64, ProgressBar> = HashMap::new();
    loop {
        let snapshot = engine.task_snapshot();
        for task in &snapshot {
            if task.id < start_id {
                continue;
            }
            let bar = bars.entry(task.id).or_insert_with(|| {
                let bar = multi.add(ProgressBar::new(0));
                if let Ok(style) = ProgressStyle::with_template(
                    "{spinner:.green} [{bar:30.cyan/blue}] {bytes}/{total_bytes} {msg}",
                ) {
                    bar.set_style(style.progress_chars("=>-"));
                }
                if let Some(total) = task.total_bytes {
                    bar.set_length(total);
                }
                bar.set_message(format!("#{} {}", task.id, task.url));
                bar
            });
            if let Some(total) = task.total_bytes {
                bar.set_length(total);
            }
            bar.set_position(task.bytes_done);
            match task.status {
                TaskStatus::Completed => bar.finish_with_message(format!("#{} done", task.id)),
                TaskStatus::Failed => bar.abandon_with_message(format!(
                    "#{} failed: {}",
                    task.id,
                    task.error.clone().unwrap_or_default()
                )),
                _ => {}
            }
        }
        let all_done = snapshot.iter().all(|t| {
            t.id < start_id || matches!(t.status, TaskStatus::Completed | TaskStatus::Failed)
        });
        if all_done {
            break;
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    Ok(())
}

#[tokio::main(flavor = "multi_thread")]
async fn main() {
    if let Err(code) = run().await {
        eprintln!("error: {code:#}");
        std::process::exit(1);
    }
}

async fn run() -> Result<()> {
    let cli = Cli::parse();
    match cli.command {
        Command::Get {
            url,
            output,
            connections,
            rate_limit,
            sha256,
            filename,
            allow_private_network,
        } => {
            let cfg = base_config(rate_limit, allow_private_network)?;
            let engine = DownloadEngine::new(cfg)?;
            let multi = MultiProgress::new();
            let start_id = engine.task_snapshot().len() as u64;
            let handle = tokio::spawn({
                let engine = engine.clone();
                async move {
                    let mut req = DownloadRequest::new(url, output);
                    req.connections = connections;
                    req.sha256 = sha256;
                    req.filename = filename;
                    engine.download(req).await
                }
            });
            poll_until_done(&engine, &multi, start_id).await?;
            let outcome = handle.await??;
            println!(
                "downloaded {} bytes to {} in {:.2}s ({} segments, resumed: {}, sha256 verified: {})",
                outcome.bytes,
                outcome.output_path,
                outcome.duration_secs,
                outcome.segments_used,
                outcome.resumed,
                outcome.sha256_verified
            );
        }
        Command::Batch {
            file,
            output,
            concurrent_files,
            segments,
            rate_limit,
            log_dir,
            log_max_entries,
            log_max_bytes,
            allow_private_network,
        } => {
            let mut cfg = base_config(rate_limit, allow_private_network)?;
            if let Some(n) = concurrent_files {
                cfg.max_concurrent_files = n;
            }
            if let Some(n) = segments {
                cfg.segments_per_file = n;
            }
            let log_rotation = LogRotationConfig {
                max_entries: log_max_entries,
                max_bytes: log_max_bytes,
            };
            cfg.log_rotation = log_rotation.clone();
            let engine = DownloadEngine::new(cfg)?;
            if let Some(dir) = &log_dir {
                let logger = RotatingLogger::new(dir, "lombokdownload", log_rotation.clone())?;
                engine.attach_logger(Arc::new(logger));
            }

            let content = std::fs::read_to_string(&file)
                .with_context(|| format!("cannot read batch file {}", file.display()))?;
            let entries = if file
                .extension()
                .is_some_and(|e| e.eq_ignore_ascii_case("csv"))
            {
                parse_csv_batch(&content)
            } else {
                parse_txt_batch(&content)
            }
            .map_err(|e| anyhow!("{e}"))
            .with_context(|| format!("invalid batch file {}", file.display()))?;
            anyhow::ensure!(!entries.is_empty(), "batch file contains no URLs");

            let multi = MultiProgress::new();
            let start_id = engine.task_snapshot().len() as u64;
            let engine2 = engine.clone();
            let handle =
                tokio::spawn(async move { engine2.download_batch(&entries, &output).await });
            poll_until_done(&engine, &multi, start_id).await?;
            let summary = handle.await??;
            println!(
                "batch: {} succeeded, {} failed of {} files",
                summary.succeeded, summary.failed, summary.total
            );
            if let Some(dir) = &log_dir {
                println!("activity log written to {}", dir.display());
            }
            if summary.failed > 0 {
                return Err(anyhow!("{} file(s) failed", summary.failed));
            }
        }
        Command::Resume {
            meta,
            allow_private_network,
        } => {
            let resume_cfg = DownloadConfig {
                allow_private_network,
                ..DownloadConfig::default()
            };
            let engine = DownloadEngine::new(resume_cfg)?;
            let multi = MultiProgress::new();
            let start_id = engine.task_snapshot().len() as u64;
            let engine2 = engine.clone();
            let meta_path = meta.clone();
            let handle = tokio::spawn(async move { engine2.resume(&meta_path).await });
            poll_until_done(&engine, &multi, start_id).await?;
            let outcome = handle.await??;
            println!(
                "resumed {} bytes to {} in {:.2}s",
                outcome.bytes, outcome.output_path, outcome.duration_secs
            );
        }
        Command::Verify { file, sha256 } => {
            let actual = sha256_file(&file).await?;
            if actual.eq_ignore_ascii_case(&sha256) {
                println!("{file:?} SHA-256 OK ({actual})");
            } else {
                return Err(anyhow!(
                    "checksum mismatch for {file:?}: expected {sha256}, got {actual}"
                ));
            }
        }
    }
    Ok(())
}

async fn sha256_file(path: &Path) -> Result<String> {
    let mut f = tokio::fs::File::open(path)
        .await
        .with_context(|| format!("cannot open {}", path.display()))?;
    let mut hasher = Sha256::new();
    let mut buf = vec![0u8; 64 * 1024];
    loop {
        let n = f.read(&mut buf).await?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
    }
    let _ = f.seek(std::io::SeekFrom::End(0)).await;
    Ok(hasher
        .finalize()
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect())
}
