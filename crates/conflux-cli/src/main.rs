use std::path::PathBuf;
use std::time::Instant;

use clap::{Parser, Subcommand};
use conflux_engine::{list_interfaces, DownloadRequest, Engine};
use url::Url;

#[derive(Parser, Debug)]
#[command(name = "conflux", about = "Conflux download engine CLI")]
struct Cli {
    #[command(subcommand)]
    cmd: Command,
}

#[derive(Subcommand, Debug)]
enum Command {
    /// List usable network interfaces.
    Interfaces,
    /// Download a URL.
    Download {
        url: String,
        #[arg(long)]
        out: PathBuf,
        #[arg(long, default_value_t = 8)]
        connections: usize,
        /// Comma-separated interface names, for example lo0,en0
        #[arg(long)]
        interfaces: Option<String>,
        #[arg(long, default_value_t = false)]
        allow_metered: bool,
        #[arg(long)]
        sha256: Option<String>,
        #[arg(long, default_value_t = 0)]
        limit: u64,
        #[arg(long, default_value_t = true, action = clap::ArgAction::Set)]
        resume: bool,
    },
}

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    tracing_subscriber::fmt()
        .with_env_filter(tracing_subscriber::EnvFilter::from_default_env())
        .init();
    let cli = Cli::parse();
    match cli.cmd {
        Command::Interfaces => {
            for iface in list_interfaces()? {
                println!(
                    "{:<8} {:<16} {:<10} ipv4={:?} metered_hint={} loopback={}",
                    iface.name,
                    iface.display_name,
                    format!("{:?}", iface.kind),
                    iface.ipv4(),
                    iface.metered_hint,
                    iface.loopback
                );
            }
        }
        Command::Download {
            url,
            out,
            connections,
            interfaces,
            allow_metered,
            sha256,
            limit,
            resume,
        } => {
            let url = Url::parse(&url)?;
            let looks_like_dir = out.is_dir() || out.extension().is_none() && !out.exists();
            let dest_dir = if looks_like_dir && out.extension().is_none() {
                out.clone()
            } else if out.is_dir() {
                out.clone()
            } else {
                out.parent()
                    .unwrap_or(std::path::Path::new("."))
                    .to_path_buf()
            };
            let filename = if dest_dir == out {
                None
            } else {
                out.file_name().map(|s| s.to_string_lossy().into_owned())
            };
            let mut req = DownloadRequest::new(url, dest_dir);
            req.filename = filename;
            req.connections = connections;
            req.allow_metered = allow_metered;
            req.sha256 = sha256;
            req.speed_limit = limit;
            req.resume = resume;
            if let Some(list) = interfaces {
                req.interfaces = list
                    .split(',')
                    .map(|s| s.trim().to_string())
                    .filter(|s| !s.is_empty())
                    .collect();
            }
            let engine = Engine::new()?;
            let start = Instant::now();
            let (tx, mut rx) = tokio::sync::watch::channel(conflux_engine::ProgressSnapshot {
                downloaded: 0,
                total: None,
                bps: 0.0,
                connections: 0,
                interfaces: vec![],
                segments: vec![],
                state: "starting".into(),
            });
            let printer = tokio::spawn(async move {
                while rx.changed().await.is_ok() {
                    let snap = rx.borrow().clone();
                    let total = snap
                        .total
                        .map(|t| format!("{:.1} MiB", t as f64 / (1024.0 * 1024.0)))
                        .unwrap_or_else(|| "?".into());
                    eprint!(
                        "\r{}  {:.1} MiB / {}  {:.2} MiB/s  {} conn   ",
                        snap.state,
                        snap.downloaded as f64 / (1024.0 * 1024.0),
                        total,
                        snap.bps / (1024.0 * 1024.0),
                        snap.connections
                    );
                    for iface in &snap.interfaces {
                        eprint!(
                            " | {} {:.2} MiB/s",
                            iface.name,
                            iface.bps / (1024.0 * 1024.0)
                        );
                    }
                }
            });
            let done = engine.download_with_progress(req, tx).await?;
            printer.abort();
            eprintln!();
            let secs = start.elapsed().as_secs_f64().max(0.001);
            println!(
                "saved {} ({} bytes) in {:.2}s ({:.2} MiB/s)",
                done.path.display(),
                done.bytes,
                secs,
                (done.bytes as f64 / secs) / (1024.0 * 1024.0)
            );
            if let Some(hash) = done.sha256 {
                println!("sha256 {hash}");
            }
            for iface in done.interfaces {
                println!(
                    "  {}  {} bytes  {:.0} B/s  {} connections",
                    iface.name, iface.bytes, iface.bps, iface.connections
                );
            }
        }
    }
    Ok(())
}
