use std::net::SocketAddr;
use std::time::Duration;

use clap::Parser;
use conflux_testserver::{ServerConfig, TestServer};

#[derive(Parser, Debug)]
#[command(name = "conflux-testserver")]
struct Args {
    #[arg(long, default_value = "127.0.0.1:0")]
    bind: SocketAddr,
    #[arg(long, default_value_t = 0)]
    port: u16,
    #[arg(long, default_value = "8M")]
    size: String,
    #[arg(long, default_value_t = 1)]
    seed: u64,
    #[arg(long, default_value = "0")]
    throttle: String,
    #[arg(long, default_value_t = true)]
    ranges: bool,
    #[arg(long, default_value_t = 0)]
    ttfb_ms: u64,
    #[arg(long)]
    drop_after: Option<String>,
    #[arg(long)]
    max_connections: Option<u64>,
}

#[tokio::main]
async fn main() -> anyhow_free::Result {
    tracing_subscriber::fmt().with_env_filter("info").init();
    let args = Args::parse();
    let mut bind = args.bind;
    if args.port != 0 {
        bind.set_port(args.port);
    }
    let cfg = ServerConfig {
        bind,
        size: parse_size(&args.size)?,
        seed: args.seed,
        throttle: parse_size(&args.throttle)?,
        ranges: args.ranges,
        ttfb: Duration::from_millis(args.ttfb_ms),
        drop_after: args.drop_after.as_deref().map(parse_size).transpose()?,
        max_connections: args.max_connections,
        etag: true,
    };
    let server = TestServer::start(cfg.clone()).await?;
    println!("listening on {}", server.url());
    println!(
        "size={} throttle={} ranges={} sha256={}",
        cfg.size,
        cfg.throttle,
        cfg.ranges,
        conflux_testserver::pattern_sha256(cfg.seed, cfg.size)
    );
    use std::io::Write;
    let _ = std::io::stdout().flush();
    tokio::signal::ctrl_c().await.ok();
    Ok(())
}

mod anyhow_free {
    pub type Result = std::result::Result<(), Box<dyn std::error::Error + Send + Sync>>;
}

fn parse_size(s: &str) -> Result<u64, String> {
    let s = s.trim();
    if s == "0" {
        return Ok(0);
    }
    let (num, mul) = if let Some(n) = s.strip_suffix(['K', 'k']) {
        (n, 1024u64)
    } else if let Some(n) = s.strip_suffix(['M', 'm']) {
        (n, 1024 * 1024)
    } else if let Some(n) = s.strip_suffix(['G', 'g']) {
        (n, 1024 * 1024 * 1024)
    } else {
        (s, 1)
    };
    let v: f64 = num.parse().map_err(|_| format!("bad size {s}"))?;
    Ok((v * mul as f64) as u64)
}
