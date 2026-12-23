use std::collections::HashMap;
use std::net::SocketAddr;
use std::sync::Arc;
use std::time::Duration;

use bytes::{Buf, BytesMut};
use rustls::pki_types::ServerName;
use rustls::ClientConfig;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;
use tokio_rustls::client::TlsStream;
use tokio_rustls::TlsConnector;
use url::Url;

use crate::bind::connect_bound;
use crate::error::{EngineError, Result};
use crate::iface::InterfaceInfo;

const MAX_HEADER: usize = 64 * 1024;
const MAX_REDIRECTS: usize = 10;

#[derive(Clone)]
pub struct TlsStack {
    connector: TlsConnector,
}

impl TlsStack {
    pub fn new() -> Result<Self> {
        let config = tls_config()?;
        Ok(Self {
            connector: TlsConnector::from(Arc::new(config)),
        })
    }
}

fn tls_config() -> Result<ClientConfig> {
    let _ = rustls::crypto::ring::default_provider().install_default();
    // Platform trust store; certificate verification stays enabled.
    Ok(<ClientConfig as rustls_platform_verifier::ConfigVerifierExt>::with_platform_verifier())
}

enum Stream {
    Plain(TcpStream),
    Tls(TlsStream<TcpStream>),
}

impl Stream {
    async fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        match self {
            Stream::Plain(s) => s.read(buf).await,
            Stream::Tls(s) => s.read(buf).await,
        }
    }

    async fn write_all(&mut self, buf: &[u8]) -> std::io::Result<()> {
        match self {
            Stream::Plain(s) => s.write_all(buf).await,
            Stream::Tls(s) => s.write_all(buf).await,
        }
    }
}

pub struct HttpConnection {
    stream: Stream,
    buf: BytesMut,
}

#[derive(Debug, Clone)]
pub struct ResponseHead {
    pub status: u16,
    pub headers: HashMap<String, String>,
    pub content_length: Option<u64>,
    pub chunked: bool,
}

impl ResponseHead {
    pub fn header(&self, name: &str) -> Option<&str> {
        self.headers.get(&name.to_ascii_lowercase()).map(String::as_str)
    }
}

#[derive(Debug, Clone)]
pub struct ProbeInfo {
    pub final_url: Url,
    pub size: Option<u64>,
    pub ranges: bool,
    pub etag: Option<String>,
    pub last_modified: Option<String>,
    pub filename: Option<String>,
    pub content_type: Option<String>,
}

impl HttpConnection {
    pub async fn connect(
        iface: &InterfaceInfo,
        url: &Url,
        tls: &TlsStack,
    ) -> Result<Self> {
        let host = url
            .host_str()
            .ok_or_else(|| EngineError::InvalidUrl("missing host".into()))?;
        let port = url.port_or_known_default().unwrap_or(80);
        let addr = resolve(host, port).await?;
        let tcp = connect_bound(iface, addr).await?;
        let stream = if url.scheme() == "https" {
            let name = ServerName::try_from(host.to_string())
                .map_err(|_| EngineError::Tls(format!("invalid DNS name {host}")))?;
            let tls_stream = tls
                .connector
                .connect(name, tcp)
                .await
                .map_err(|e| EngineError::Tls(e.to_string()))?;
            Stream::Tls(tls_stream)
        } else if url.scheme() == "http" {
            Stream::Plain(tcp)
        } else {
            return Err(EngineError::UnsupportedScheme(url.scheme().into()));
        };
        Ok(Self {
            stream,
            buf: BytesMut::with_capacity(16 * 1024),
        })
    }

    pub async fn send_get(
        &mut self,
        url: &Url,
        range: Option<(u64, Option<u64>)>,
        if_range: Option<&str>,
        extra: &[(String, String)],
    ) -> Result<ResponseHead> {
        let host = host_header(url);
        let path = path_and_query(url);
        let mut req = format!(
            "GET {path} HTTP/1.1\r\nHost: {host}\r\nUser-Agent: conflux/0.1\r\nAccept: */*\r\nAccept-Encoding: identity\r\nConnection: keep-alive\r\n"
        );
        if let Some((start, end)) = range {
            match end {
                Some(end) => req.push_str(&format!("Range: bytes={start}-{end}\r\n")),
                None => req.push_str(&format!("Range: bytes={start}-\r\n")),
            }
        }
        if let Some(v) = if_range {
            req.push_str(&format!("If-Range: {v}\r\n"));
        }
        for (k, v) in extra {
            req.push_str(&format!("{k}: {v}\r\n"));
        }
        req.push_str("\r\n");
        self.stream
            .write_all(req.as_bytes())
            .await
            .map_err(|e| EngineError::network(e.to_string()))?;
        self.read_head().await
    }

    async fn read_head(&mut self) -> Result<ResponseHead> {
        loop {
            if let Some(head) = parse_head(&self.buf)? {
                let n = head_len(&self.buf)?;
                self.buf.advance(n);
                return Ok(head);
            }
            if self.buf.len() > MAX_HEADER {
                return Err(EngineError::network("HTTP headers too large"));
            }
            let mut tmp = [0u8; 4096];
            let n = self
                .stream
                .read(&mut tmp)
                .await
                .map_err(|e| EngineError::network(e.to_string()))?;
            if n == 0 {
                return Err(EngineError::network("connection closed before headers"));
            }
            self.buf.extend_from_slice(&tmp[..n]);
        }
    }

    pub async fn read_body(
        &mut self,
        head: &ResponseHead,
        mut on_chunk: impl FnMut(&[u8]) -> Result<bool>,
    ) -> Result<u64> {
        if head.chunked {
            self.read_chunked(&mut on_chunk).await
        } else if let Some(len) = head.content_length {
            self.read_exact_body(len, &mut on_chunk).await
        } else {
            self.read_until_close(&mut on_chunk).await
        }
    }

    async fn read_exact_body(
        &mut self,
        mut left: u64,
        on_chunk: &mut impl FnMut(&[u8]) -> Result<bool>,
    ) -> Result<u64> {
        let mut got = 0u64;
        while left > 0 {
            if self.buf.is_empty() {
                let mut tmp = vec![0u8; 64 * 1024];
                let n = tokio::time::timeout(Duration::from_secs(30), self.stream.read(&mut tmp))
                    .await
                    .map_err(|_| EngineError::network("read timeout"))?
                    .map_err(|e| EngineError::network(e.to_string()))?;
                if n == 0 {
                    return Err(EngineError::network("connection closed mid-body"));
                }
                self.buf.extend_from_slice(&tmp[..n]);
            }
            let take = (self.buf.len() as u64).min(left) as usize;
            let stop = !on_chunk(&self.buf[..take])?;
            self.buf.advance(take);
            left -= take as u64;
            got += take as u64;
            if stop {
                return Ok(got);
            }
        }
        Ok(got)
    }

    async fn read_until_close(
        &mut self,
        on_chunk: &mut impl FnMut(&[u8]) -> Result<bool>,
    ) -> Result<u64> {
        let mut got = 0u64;
        loop {
            if !self.buf.is_empty() {
                let stop = !on_chunk(&self.buf)?;
                got += self.buf.len() as u64;
                self.buf.clear();
                if stop {
                    return Ok(got);
                }
            }
            let mut tmp = vec![0u8; 64 * 1024];
            let n = self
                .stream
                .read(&mut tmp)
                .await
                .map_err(|e| EngineError::network(e.to_string()))?;
            if n == 0 {
                return Ok(got);
            }
            self.buf.extend_from_slice(&tmp[..n]);
        }
    }

    async fn read_chunked(
        &mut self,
        on_chunk: &mut impl FnMut(&[u8]) -> Result<bool>,
    ) -> Result<u64> {
        let mut got = 0u64;
        loop {
            let size = self.read_chunk_size().await?;
            if size == 0 {
                self.consume_trailers().await?;
                return Ok(got);
            }
            let mut left = size;
            while left > 0 {
                if self.buf.is_empty() {
                    self.fill().await?;
                }
                let take = (self.buf.len() as u64).min(left) as usize;
                let stop = !on_chunk(&self.buf[..take])?;
                self.buf.advance(take);
                left -= take as u64;
                got += take as u64;
                if stop {
                    return Ok(got);
                }
            }
            self.expect_crlf().await?;
        }
    }

    async fn read_chunk_size(&mut self) -> Result<u64> {
        loop {
            if let Some(pos) = find_crlf(&self.buf) {
                let line = std::str::from_utf8(&self.buf[..pos])
                    .map_err(|_| EngineError::network("bad chunk size"))?;
                let size = u64::from_str_radix(line.split(';').next().unwrap_or("").trim(), 16)
                    .map_err(|_| EngineError::network("bad chunk size"))?;
                self.buf.advance(pos + 2);
                return Ok(size);
            }
            self.fill().await?;
        }
    }

    async fn expect_crlf(&mut self) -> Result<()> {
        while self.buf.len() < 2 {
            self.fill().await?;
        }
        if &self.buf[..2] != b"\r\n" {
            return Err(EngineError::network("missing chunk CRLF"));
        }
        self.buf.advance(2);
        Ok(())
    }

    async fn consume_trailers(&mut self) -> Result<()> {
        loop {
            if self.buf.starts_with(b"\r\n") {
                self.buf.advance(2);
                return Ok(());
            }
            if let Some(pos) = find_double_crlf(&self.buf) {
                self.buf.advance(pos + 4);
                return Ok(());
            }
            if self.buf.len() > MAX_HEADER {
                return Err(EngineError::network("trailers too large"));
            }
            if self.fill_eof().await? == 0 {
                return Ok(());
            }
        }
    }

    async fn fill(&mut self) -> Result<()> {
        if self.fill_eof().await? == 0 {
            return Err(EngineError::network("connection closed"));
        }
        Ok(())
    }

    async fn fill_eof(&mut self) -> Result<usize> {
        let mut tmp = [0u8; 8192];
        let n = self
            .stream
            .read(&mut tmp)
            .await
            .map_err(|e| EngineError::network(e.to_string()))?;
        if n > 0 {
            self.buf.extend_from_slice(&tmp[..n]);
        }
        Ok(n)
    }
}

pub async fn probe(iface: &InterfaceInfo, url: &Url, tls: &TlsStack) -> Result<ProbeInfo> {
    let mut current = url.clone();
    for _ in 0..MAX_REDIRECTS {
        let mut conn = HttpConnection::connect(iface, &current, tls).await?;
        let head = conn
            .send_get(&current, Some((0, Some(1023))), None, &[])
            .await?;
        if is_redirect(head.status) {
            current = redirect_url(&current, &head)?;
            continue;
        }
        if head.status == 206 {
            let size = parse_content_range_total(head.header("content-range"));
            drain_quietly(&mut conn, &head).await?;
            return Ok(probe_from_head(current, head, size, true));
        }
        if head.status == 200 {
            let size = head.content_length;
            drain_quietly(&mut conn, &head).await?;
            return Ok(probe_from_head(current, head, size, false));
        }
        if head.status == 416 {
            // Retry without Range.
            let mut conn = HttpConnection::connect(iface, &current, tls).await?;
            let head = conn.send_get(&current, None, None, &[]).await?;
            if head.status != 200 {
                return Err(EngineError::Http {
                    status: head.status,
                    message: "probe failed".into(),
                });
            }
            let size = head.content_length;
            drain_quietly(&mut conn, &head).await?;
            return Ok(probe_from_head(current, head, size, false));
        }
        return Err(EngineError::Http {
            status: head.status,
            message: "probe failed".into(),
        });
    }
    Err(EngineError::network("too many redirects"))
}

fn probe_from_head(url: Url, head: ResponseHead, size: Option<u64>, ranges: bool) -> ProbeInfo {
    ProbeInfo {
        filename: head
            .header("content-disposition")
            .and_then(crate::filename::filename_from_disposition),
        content_type: head.header("content-type").map(str::to_string),
        etag: head.header("etag").map(str::to_string),
        last_modified: head.header("last-modified").map(str::to_string),
        final_url: url,
        size,
        ranges,
    }
}

async fn drain_quietly(conn: &mut HttpConnection, head: &ResponseHead) -> Result<()> {
    conn.read_body(head, |_| Ok(true)).await?;
    Ok(())
}

pub async fn resolve(host: &str, port: u16) -> Result<SocketAddr> {
    let mut addrs: Vec<SocketAddr> = tokio::net::lookup_host((host, port))
        .await
        .map_err(|e| EngineError::network(format!("DNS {host}: {e}")))?
        .collect();
    addrs.sort_by_key(|a| if a.is_ipv4() { 0 } else { 1 });
    addrs
        .into_iter()
        .next()
        .ok_or_else(|| EngineError::network(format!("no addresses for {host}")))
}

fn host_header(url: &Url) -> String {
    let host = url.host_str().unwrap_or("");
    match url.port() {
        Some(p) => format!("{host}:{p}"),
        None => host.to_string(),
    }
}

fn path_and_query(url: &Url) -> String {
    let mut p = url.path().to_string();
    if p.is_empty() {
        p.push('/');
    }
    if let Some(q) = url.query() {
        p.push('?');
        p.push_str(q);
    }
    p
}

fn is_redirect(status: u16) -> bool {
    matches!(status, 301 | 302 | 303 | 307 | 308)
}

fn redirect_url(current: &Url, head: &ResponseHead) -> Result<Url> {
    let loc = head
        .header("location")
        .ok_or_else(|| EngineError::network("redirect without Location"))?;
    current
        .join(loc)
        .map_err(|e| EngineError::InvalidUrl(e.to_string()))
}

pub fn parse_content_range_total(value: Option<&str>) -> Option<u64> {
    let v = value?;
    let total = v.rsplit('/').next()?;
    if total == "*" {
        None
    } else {
        total.parse().ok()
    }
}

pub fn parse_content_range_start(value: Option<&str>) -> Option<u64> {
    let v = value?;
    let rest = v.strip_prefix("bytes ")?;
    let start = rest.split('-').next()?;
    start.parse().ok()
}

fn parse_head(buf: &[u8]) -> Result<Option<ResponseHead>> {
    let mut headers = [httparse::EMPTY_HEADER; 64];
    let mut res = httparse::Response::new(&mut headers);
    match res.parse(buf) {
        Ok(httparse::Status::Partial) => Ok(None),
        Ok(httparse::Status::Complete(_)) => {
            let status = res.code.unwrap_or(0);
            let mut map = HashMap::new();
            for h in res.headers.iter() {
                let name = h.name.to_ascii_lowercase();
                let value = String::from_utf8_lossy(h.value).trim().to_string();
                map.entry(name)
                    .and_modify(|e: &mut String| {
                        e.push_str(", ");
                        e.push_str(&value);
                    })
                    .or_insert(value);
            }
            let chunked = map
                .get("transfer-encoding")
                .map(|v| v.to_ascii_lowercase().contains("chunked"))
                .unwrap_or(false);
            let content_length = if chunked {
                None
            } else {
                map.get("content-length").and_then(|v| v.parse().ok())
            };
            Ok(Some(ResponseHead {
                status,
                headers: map,
                content_length,
                chunked,
            }))
        }
        Err(e) => Err(EngineError::network(format!("HTTP parse: {e}"))),
    }
}

fn head_len(buf: &[u8]) -> Result<usize> {
    let mut headers = [httparse::EMPTY_HEADER; 64];
    let mut res = httparse::Response::new(&mut headers);
    match res.parse(buf) {
        Ok(httparse::Status::Complete(n)) => Ok(n),
        _ => Err(EngineError::network("incomplete headers")),
    }
}

fn find_crlf(buf: &[u8]) -> Option<usize> {
    buf.windows(2).position(|w| w == b"\r\n")
}

fn find_double_crlf(buf: &[u8]) -> Option<usize> {
    buf.windows(4).position(|w| w == b"\r\n\r\n")
}

pub fn if_range_value(etag: Option<&str>, last_modified: Option<&str>) -> Option<String> {
    if let Some(etag) = etag {
        if !etag.starts_with("W/") && !etag.starts_with("w/") {
            return Some(etag.to_string());
        }
    }
    last_modified.map(str::to_string)
}

pub fn strong_etag_changed(expected: Option<&str>, seen: Option<&str>) -> bool {
    match (expected, seen) {
        (Some(a), Some(b)) => normalize_etag(a) != normalize_etag(b),
        _ => false,
    }
}

fn normalize_etag(v: &str) -> String {
    v.trim()
        .trim_start_matches("W/")
        .trim_start_matches("w/")
        .trim_matches('"')
        .to_string()
}
