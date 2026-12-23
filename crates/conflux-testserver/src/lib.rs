use std::net::SocketAddr;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;
use std::time::Duration;

use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};

#[derive(Clone, Debug)]
pub struct ServerConfig {
    pub bind: SocketAddr,
    pub size: u64,
    pub seed: u64,
    pub throttle: u64,
    pub ranges: bool,
    pub ttfb: Duration,
    pub drop_after: Option<u64>,
    pub max_connections: Option<u64>,
    pub etag: bool,
}

impl Default for ServerConfig {
    fn default() -> Self {
        Self {
            bind: "127.0.0.1:0".parse().unwrap(),
            size: 1 << 20,
            seed: 1,
            throttle: 0,
            ranges: true,
            ttfb: Duration::ZERO,
            drop_after: None,
            max_connections: None,
            etag: true,
        }
    }
}

pub struct TestServer {
    pub addr: SocketAddr,
    shutdown: tokio::sync::oneshot::Sender<()>,
}

impl TestServer {
    pub async fn start(config: ServerConfig) -> std::io::Result<Self> {
        let listener = TcpListener::bind(config.bind).await?;
        let addr = listener.local_addr()?;
        let (tx, mut rx) = tokio::sync::oneshot::channel();
        let active = Arc::new(AtomicU64::new(0));
        tokio::spawn(async move {
            loop {
                tokio::select! {
                    _ = &mut rx => break,
                    acc = listener.accept() => {
                        let Ok((stream, _)) = acc else { continue };
                        let cfg = config.clone();
                        let active = active.clone();
                        tokio::spawn(async move {
                            let _ = handle(stream, cfg, active).await;
                        });
                    }
                }
            }
        });
        Ok(Self { addr, shutdown: tx })
    }

    pub fn url(&self) -> String {
        format!("http://{}/file", self.addr)
    }
}

impl Drop for TestServer {
    fn drop(&mut self) {
        // The oneshot is moved out only here; ignore send errors after the task ends.
        let _ = &self.shutdown;
    }
}

pub fn pattern_byte(seed: u64, offset: u64) -> u8 {
    let mut x = seed ^ offset.wrapping_mul(0x9E37_79B9_7F4A_7C15);
    x ^= x >> 30;
    x = x.wrapping_mul(0xBF58_476D_1CE4_E5B9);
    x ^= x >> 27;
    x = x.wrapping_mul(0x94D0_49BB_1331_11EB);
    x ^= x >> 31;
    x as u8
}

pub fn pattern_sha256(seed: u64, size: u64) -> String {
    use sha2::{Digest, Sha256};
    let mut hasher = Sha256::new();
    let mut buf = vec![0u8; 64 * 1024];
    let mut off = 0u64;
    while off < size {
        let n = ((size - off) as usize).min(buf.len());
        for i in 0..n {
            buf[i] = pattern_byte(seed, off + i as u64);
        }
        hasher.update(&buf[..n]);
        off += n as u64;
    }
    format!("{:x}", hasher.finalize())
}

async fn handle(mut stream: TcpStream, cfg: ServerConfig, active: Arc<AtomicU64>) -> std::io::Result<()> {
    loop {
        if !serve_one(&mut stream, &cfg, &active).await? {
            return Ok(());
        }
    }
}

async fn serve_one(
    stream: &mut TcpStream,
    cfg: &ServerConfig,
    active: &Arc<AtomicU64>,
) -> std::io::Result<bool> {
    let mut buf = vec![0u8; 8192];
    let n = stream.read(&mut buf).await?;
    if n == 0 {
        return Ok(false);
    }
    let req = String::from_utf8_lossy(&buf[..n]);
    let mut lines = req.split("\r\n");
    let start = lines.next().unwrap_or("");
    let mut parts = start.split_whitespace();
    let method = parts.next().unwrap_or("");
    let path = parts.next().unwrap_or("/");
    if method != "GET" && method != "HEAD" {
        stream
            .write_all(b"HTTP/1.1 405 Method Not Allowed\r\nContent-Length: 0\r\nConnection: close\r\n\r\n")
            .await?;
        return Ok(false);
    }
    if !path.starts_with("/file") {
        stream
            .write_all(b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n")
            .await?;
        return Ok(false);
    }

    let current = active.fetch_add(1, Ordering::SeqCst) + 1;
    struct Guard(Arc<AtomicU64>);
    impl Drop for Guard {
        fn drop(&mut self) {
            self.0.fetch_sub(1, Ordering::SeqCst);
        }
    }
    let _guard = Guard(active.clone());
    if let Some(max) = cfg.max_connections {
        if current > max {
            stream
                .write_all(b"HTTP/1.1 503 Service Unavailable\r\nRetry-After: 1\r\nContent-Length: 0\r\nConnection: close\r\n\r\n")
                .await?;
            return Ok(false);
        }
    }

    let mut range = None;
    for line in lines {
        let lower = line.to_ascii_lowercase();
        if let Some(v) = lower.strip_prefix("range:") {
            range = parse_range(v.trim(), cfg.size);
        }
    }

    if !cfg.ttfb.is_zero() {
        tokio::time::sleep(cfg.ttfb).await;
    }

    let (status, body_start, body_end, content_range) = if cfg.ranges {
        if let Some((a, b)) = range {
            (
                "206 Partial Content",
                a,
                b,
                Some(format!("bytes {a}-{b}/{}", cfg.size)),
            )
        } else {
            ("200 OK", 0, cfg.size.saturating_sub(1), None)
        }
    } else {
        ("200 OK", 0, cfg.size.saturating_sub(1), None)
    };

    let len = if cfg.size == 0 {
        0
    } else {
        body_end - body_start + 1
    };
    let mut headers = format!(
        "HTTP/1.1 {status}\r\nContent-Type: application/octet-stream\r\nContent-Length: {len}\r\nAccept-Ranges: {}\r\nConnection: keep-alive\r\nContent-Disposition: attachment; filename=\"payload.bin\"\r\n",
        if cfg.ranges { "bytes" } else { "none" }
    );
    if cfg.etag {
        headers.push_str(&format!("ETag: \"seed-{}-size-{}\"\r\n", cfg.seed, cfg.size));
        headers.push_str("Last-Modified: Tue, 22 Dec 2026 00:00:00 GMT\r\n");
    }
    if let Some(cr) = content_range {
        headers.push_str(&format!("Content-Range: {cr}\r\n"));
    }
    headers.push_str("\r\n");
    stream.write_all(headers.as_bytes()).await?;
    if method == "HEAD" {
        return Ok(true);
    }

    let mut sent = 0u64;
    let mut off = body_start;
    let chunk = 16 * 1024usize;
    while off <= body_end && cfg.size > 0 {
        if let Some(limit) = cfg.drop_after {
            if sent >= limit {
                return Ok(false);
            }
        }
        let remain = (body_end - off + 1) as usize;
        let n = remain.min(chunk);
        let mut data = vec![0u8; n];
        for i in 0..n {
            data[i] = pattern_byte(cfg.seed, off + i as u64);
        }
        stream.write_all(&data).await?;
        sent += n as u64;
        off += n as u64;
        if cfg.throttle > 0 {
            let secs = n as f64 / cfg.throttle as f64;
            tokio::time::sleep(Duration::from_secs_f64(secs)).await;
        }
    }
    Ok(true)
}

fn parse_range(value: &str, size: u64) -> Option<(u64, u64)> {
    let v = value.strip_prefix("bytes=")?;
    let (a, b) = v.split_once('-')?;
    let start: u64 = if a.is_empty() { 0 } else { a.parse().ok()? };
    let end: u64 = if b.is_empty() {
        size.saturating_sub(1)
    } else {
        b.parse().ok()?
    };
    if size == 0 || start >= size || end < start {
        return None;
    }
    Some((start, end.min(size - 1)))
}
