//! `lombokdownload-nmh` — Native Messaging Host binary.
//!
//! Modes:
//! * `lombokdownload-nmh run` — speak the framed JSON protocol on stdio
//!   (this is what the browser launches; `run` is the default).
//! * `lombokdownload-nmh install --chrome-id <ID> --firefox-id <ID>` — write
//!   the native-messaging host manifests (Linux/macOS files, Windows HKCU).

use std::io::{self, BufReader, Write};
use std::path::PathBuf;

use anyhow::{Context, Result};
use clap::{Parser, Subcommand};

use lombokdownload_nmh::{
    handle_message, install_host_manifests, read_message, write_message, HostState, HOST_NAME,
    MAX_MESSAGE_BYTES,
};

#[derive(Parser)]
#[command(
    name = "lombokdownload-nmh",
    version = lombokdownload_core::VERSION,
    about = "Secure Native Messaging Host bridging browser extensions to the LombokDownload engine"
)]
struct Cli {
    #[command(subcommand)]
    command: Option<Command>,
}

#[derive(Subcommand)]
enum Command {
    /// Run the host on stdio (browser mode, default).
    Run {
        /// Directory where enqueued downloads are stored.
        #[arg(long)]
        output_dir: Option<PathBuf>,
        /// Optional rotating `.txt` activity log directory.
        #[arg(long)]
        log_dir: Option<PathBuf>,
        /// Maximum number of files downloaded concurrently (1..=16).
        #[arg(long)]
        max_concurrent_files: Option<usize>,
        /// Allow loopback/private targets (for LANs and local testing).
        #[arg(long, default_value_t = false)]
        allow_private_network: bool,
    },
    /// Register the native messaging host manifests.
    Install {
        /// Chrome / Edge / Brave / Vivaldi extension ID (32 a-p chars).
        #[arg(long)]
        chrome_id: Option<String>,
        /// Firefox extension ID (e.g. lombokdownload@codinglombok.org).
        #[arg(long)]
        firefox_id: Option<String>,
    },
}

fn default_output_dir() -> PathBuf {
    #[cfg(unix)]
    {
        let home = std::env::var("HOME").unwrap_or_else(|_| ".".to_string());
        PathBuf::from(home).join("Downloads")
    }
    #[cfg(windows)]
    {
        std::env::var("USERPROFILE")
            .map(|h| PathBuf::from(h).join("Downloads"))
            .unwrap_or_else(|_| PathBuf::from("."))
    }
}

fn main() {
    if let Err(code) = real_main() {
        eprintln!("error: {code:#}");
        std::process::exit(1);
    }
}

fn real_main() -> Result<()> {
    let cli = Cli::parse();
    match cli.command.unwrap_or(Command::Run {
        output_dir: None,
        log_dir: None,
        max_concurrent_files: None,
        allow_private_network: false,
    }) {
        Command::Run {
            output_dir,
            log_dir,
            max_concurrent_files,
            allow_private_network,
        } => {
            let mut config = lombokdownload_core::config::DownloadConfig::default();
            if let Some(n) = max_concurrent_files {
                config.max_concurrent_files = n;
            }
            config.allow_private_network = allow_private_network;
            let state = HostState::new(
                config,
                output_dir.unwrap_or_else(default_output_dir),
                log_dir.as_deref(),
            )
            .context("failed to build the download engine")?;

            eprintln!(
                "{HOST_NAME}: listening on stdio (frames <= {MAX_MESSAGE_BYTES} bytes); output dir {}",
                state.output_dir.display()
            );

            let stdin = io::stdin();
            let mut reader = BufReader::new(stdin.lock());
            let mut stdout = io::stdout();
            loop {
                match read_message(&mut reader) {
                    Ok(Some(frame)) => {
                        let response = match serde_json::from_slice::<serde_json::Value>(&frame) {
                            Ok(request) => handle_message(&state, request),
                            Err(e) => serde_json::json!({
                                "requestId": 0,
                                "error": {"code": -32700, "message": format!("malformed JSON request: {e}")}
                            }),
                        };
                        let bytes = serde_json::to_vec(&response)?;
                        write_message(&mut stdout, &bytes)?;
                    }
                    Ok(None) => {
                        eprintln!("{HOST_NAME}: stdin closed, shutting down");
                        break;
                    }
                    Err(e) => {
                        eprintln!("{HOST_NAME}: framing error: {e}");
                        break;
                    }
                }
            }
            stdout.flush()?;
            Ok(())
        }
        Command::Install {
            chrome_id,
            firefox_id,
        } => {
            anyhow::ensure!(
                chrome_id.is_some() || firefox_id.is_some(),
                "install requires --chrome-id and/or --firefox-id"
            );
            let exe = std::env::current_exe().context("cannot resolve current executable")?;
            let written = install_host_manifests(
                chrome_id.as_deref(),
                firefox_id.as_deref(),
                &exe,
                &lombokdownload_nmh::home_dir(),
            )?;
            for p in &written {
                println!("wrote {}", p.display());
            }
            Ok(())
        }
    }
}
