use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

use std::sync::Mutex as StdMutex;
use tokio::sync::{watch, Mutex};
use url::Url;

use crate::checksum::sha256_file;
use crate::error::{EngineError, Result};
use crate::filename::{filename_from_url, sanitize_filename, unique_path};
use crate::http::{
    if_range_value, parse_content_range_start, probe, strong_etag_changed, HttpConnection, ProbeInfo,
    TlsStack,
};
use crate::iface::{
    find_interface, ipv4_default_is_tunnel, ipv4_egress_interface, list_interfaces, InterfaceInfo,
};
use crate::limiter::RateLimiter;
use crate::meter::SpeedMeter;
use crate::persist::{load_sidecar, save_sidecar, ResumeState, Store};
use crate::scheduler::{connection_shares, IfaceStats};
use crate::segment::{validate_partition, SegmentTable};
use crate::storage::{
    atomic_rename, create_part_file, open_part_file, part_path, sidecar_path, sync_file, write_at,
};

#[derive(Debug, Clone)]
pub struct DownloadRequest {
    pub url: Url,
    pub dest_dir: PathBuf,
    pub filename: Option<String>,
    pub connections: usize,
    pub interfaces: Vec<String>,
    pub allow_metered: bool,
    pub sha256: Option<String>,
    pub speed_limit: u64,
    pub resume: bool,
    pub db_path: Option<PathBuf>,
}

impl DownloadRequest {
    pub fn new(url: Url, dest_dir: PathBuf) -> Self {
        Self {
            url,
            dest_dir,
            filename: None,
            connections: 32,
            interfaces: Vec::new(),
            allow_metered: false,
            sha256: None,
            speed_limit: 0,
            resume: true,
            db_path: None,
        }
    }
}

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct IfaceProgress {
    pub id: String,
    pub name: String,
    pub bytes: u64,
    pub bps: f64,
    pub connections: usize,
}

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct ProgressSnapshot {
    pub downloaded: u64,
    pub total: Option<u64>,
    pub bps: f64,
    pub connections: usize,
    pub interfaces: Vec<IfaceProgress>,
    pub segments: Vec<(u64, u64, u64)>,
    pub state: String,
}

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct Completed {
    pub path: PathBuf,
    pub bytes: u64,
    pub sha256: Option<String>,
    pub interfaces: Vec<IfaceProgress>,
}

/// Lets a caller pause or cancel an in-flight download.
/// Pause and cancel both keep the part file and resume sidecar.
#[derive(Clone, Default)]
pub struct DownloadControl {
    stop: Arc<AtomicBool>,
    pause: Arc<AtomicBool>,
    cancel: Arc<AtomicBool>,
}

impl DownloadControl {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn pause(&self) {
        self.pause.store(true, Ordering::Relaxed);
    }

    pub fn cancel(&self) {
        self.cancel.store(true, Ordering::Relaxed);
    }

    pub fn is_paused(&self) -> bool {
        self.pause.load(Ordering::Relaxed)
    }

    pub fn is_cancelled(&self) -> bool {
        self.cancel.load(Ordering::Relaxed)
    }
}

struct Shared {
    table: StdMutex<SegmentTable>,
    file: std::fs::File,
    stop: Arc<AtomicBool>,
    pause: Arc<AtomicBool>,
    cancel: Arc<AtomicBool>,
    global_limit: RateLimiter,
    iface_bytes: StdMutex<HashMap<String, u64>>,
    iface_stats: Mutex<HashMap<String, IfaceStats>>,
    iface_conns: Mutex<HashMap<String, usize>>,
    errors: Mutex<Vec<String>>,
}

impl Shared {
    fn stopping(&self) -> bool {
        self.stop.load(Ordering::Relaxed)
            || self.pause.load(Ordering::Relaxed)
            || self.cancel.load(Ordering::Relaxed)
    }
}

pub struct Engine {
    tls: TlsStack,
}

impl Engine {
    pub fn new() -> Result<Self> {
        Ok(Self {
            tls: TlsStack::new()?,
        })
    }

    pub async fn download(&self, req: DownloadRequest) -> Result<Completed> {
        let (tx, _rx) = watch::channel(ProgressSnapshot {
            downloaded: 0,
            total: None,
            bps: 0.0,
            connections: 0,
            interfaces: vec![],
            segments: vec![],
            state: "starting".into(),
        });
        self.download_with_progress(req, tx).await
    }

    pub async fn download_with_progress(
        &self,
        req: DownloadRequest,
        progress: watch::Sender<ProgressSnapshot>,
    ) -> Result<Completed> {
        self.download_with_control(req, progress, DownloadControl::new())
            .await
    }

    pub async fn download_with_control(
        &self,
        req: DownloadRequest,
        progress: watch::Sender<ProgressSnapshot>,
        control: DownloadControl,
    ) -> Result<Completed> {
        if req.url.scheme() != "http" && req.url.scheme() != "https" {
            return Err(EngineError::UnsupportedScheme(req.url.scheme().into()));
        }

        let ifaces = select_interfaces(&req)?;
        if ifaces.is_empty() {
            return Err(EngineError::Other("no usable interfaces selected".into()));
        }

        let probe_iface = ifaces
            .iter()
            .find(|i| !i.loopback)
            .unwrap_or(&ifaces[0])
            .clone();
        let info = probe_with_fallback(&self.tls, &ifaces, &probe_iface, &req.url).await?;

        let name = req
            .filename
            .as_deref()
            .map(sanitize_filename)
            .or(info.filename.clone())
            .unwrap_or_else(|| filename_from_url(&info.final_url));
        std::fs::create_dir_all(&req.dest_dir).map_err(|e| EngineError::Disk(e.to_string()))?;
        let intended = req.dest_dir.join(&name);
        let intended_part = part_path(&intended);
        let intended_sidecar = sidecar_path(&intended_part);
        let final_path = if req.resume && intended_part.exists() && intended_sidecar.exists() {
            intended
        } else {
            unique_path(&req.dest_dir, &name)
        };

        let part = part_path(&final_path);
        let sidecar = sidecar_path(&part);

        let mut table;
        let file;
        let mut resume_if_range = None;
        if req.resume && sidecar.exists() && part.exists() {
            let state = load_sidecar(&sidecar)?;
            validate_resume(&state, &info)?;
            if let Some(total) = state.total_size {
                if !validate_partition(&state.segments, total) {
                    return Err(EngineError::Other("corrupt resume state".into()));
                }
                table = SegmentTable::from_states(&state.segments, total, 256 * 1024);
            } else {
                table = SegmentTable::new(info.size, 256 * 1024, info.ranges);
            }
            file = open_part_file(&part)?;
            resume_if_range = if_range_value(info.etag.as_deref(), info.last_modified.as_deref());
        } else {
            table = SegmentTable::new(info.size, 256 * 1024, info.ranges && info.size.is_some());
            file = create_part_file(&part, info.size)?;
        }

        if !info.ranges {
            table = SegmentTable::new(info.size, 256 * 1024, false);
        }

        let shared = Arc::new(Shared {
            table: StdMutex::new(table),
            file,
            stop: control.stop.clone(),
            pause: control.pause.clone(),
            cancel: control.cancel.clone(),
            global_limit: RateLimiter::new(req.speed_limit),
            iface_bytes: StdMutex::new(
                ifaces
                    .iter()
                    .map(|i| (i.id.clone(), 0u64))
                    .collect(),
            ),
            iface_stats: Mutex::new(
                ifaces
                    .iter()
                    .map(|i| (i.id.clone(), IfaceStats::new(i.id.clone())))
                    .collect(),
            ),
            iface_conns: Mutex::new(HashMap::new()),
            errors: Mutex::new(Vec::new()),
        });

        let budget = if info.ranges {
            req.connections.clamp(1, 32)
        } else {
            1
        };
        let shares = {
            let stats = shared.iface_stats.lock().await;
            let list: Vec<_> = stats.values().cloned().collect();
            connection_shares(&list, budget)
        };

        let mut workers = Vec::new();
        let mut next_id = 0u32;
        for iface in &ifaces {
            let n = shares
                .iter()
                .find(|(id, _)| id == &iface.id)
                .map(|(_, n)| *n)
                .unwrap_or(1);
            for _ in 0..n {
                let id = next_id;
                next_id += 1;
                workers.push(tokio::spawn(run_worker(
                    id,
                    iface.clone(),
                    info.final_url.clone(),
                    self.tls.clone(),
                    shared.clone(),
                    resume_if_range.clone(),
                    info.ranges,
                )));
            }
        }

        let progress_task = {
            let shared = shared.clone();
            let ifaces = ifaces.clone();
            let progress = progress.clone();
            tokio::spawn(async move {
                let mut speed = SpeedMeter::new();
                let mut iface_speed: HashMap<String, SpeedMeter> = HashMap::new();
                loop {
                    tokio::time::sleep(Duration::from_millis(250)).await;
                    let (downloaded, total, segs) = {
                        let table = shared.table.lock().expect("table");
                        (
                            table.downloaded(),
                            table.total(),
                            table
                                .live_states()
                                .into_iter()
                                .map(|s| (s.start, s.pos, s.end))
                                .collect::<Vec<_>>(),
                        )
                    };
                    let now = Instant::now();
                    speed.observe(downloaded);
                    let bps = speed.read(now);
                    let iface_bytes = shared.iface_bytes.lock().expect("iface_bytes").clone();
                    let conns = shared.iface_conns.lock().await;
                    let interfaces = ifaces
                        .iter()
                        .map(|i| {
                            let bytes = *iface_bytes.get(&i.id).unwrap_or(&0);
                            let meter = iface_speed.entry(i.id.clone()).or_default();
                            meter.observe(bytes);
                            IfaceProgress {
                                id: i.id.clone(),
                                name: i.display_name.clone(),
                                bytes,
                                bps: meter.read(now),
                                connections: *conns.get(&i.id).unwrap_or(&0),
                            }
                        })
                        .collect();
                    let done = shared.table.lock().expect("table").all_done();
                    let _ = progress.send(ProgressSnapshot {
                        downloaded,
                        total,
                        bps,
                        connections: conns.values().sum(),
                        interfaces,
                        segments: segs,
                        state: if done { "finishing" } else { "downloading" }.into(),
                    });
                    if shared.stopping() || done {
                        break;
                    }
                }
            })
        };

        // Checkpoint loop
        let checkpoint = {
            let shared = shared.clone();
            let sidecar = sidecar.clone();
            let info = info.clone();
            let part = part.clone();
            let final_path = final_path.clone();
            let url = req.url.clone();
            let db_path = req.db_path.clone();
            tokio::spawn(async move {
                loop {
                    tokio::time::sleep(Duration::from_secs(1)).await;
                    if shared.stopping() {
                        break;
                    }
                    let _ = checkpoint_now(&shared, &sidecar, &url, &info, &part, &final_path, db_path.as_ref()).await;
                    if shared.table.lock().expect("table").all_done() {
                        break;
                    }
                }
            })
        };

        for w in workers {
            let _ = w.await;
        }
        shared.stop.store(true, Ordering::Relaxed);
        let _ = progress_task.await;
        checkpoint.abort();

        if shared.pause.load(Ordering::Relaxed) {
            checkpoint_now(
                &shared,
                &sidecar,
                &req.url,
                &info,
                &part,
                &final_path,
                req.db_path.as_ref(),
            )
            .await?;
            return Err(EngineError::Paused);
        }
        if shared.cancel.load(Ordering::Relaxed) {
            checkpoint_now(
                &shared,
                &sidecar,
                &req.url,
                &info,
                &part,
                &final_path,
                req.db_path.as_ref(),
            )
            .await?;
            return Err(EngineError::Cancelled);
        }

        let (done, total) = {
            let table = shared.table.lock().expect("table");
            (
                table.all_done(),
                table.total().unwrap_or_else(|| table.downloaded()),
            )
        };
        if !done {
            let errs = shared.errors.lock().await;
            let detail = errs.last().cloned().unwrap_or_else(|| "incomplete download".into());
            drop(errs);
            checkpoint_now(
                &shared,
                &sidecar,
                &req.url,
                &info,
                &part,
                &final_path,
                req.db_path.as_ref(),
            )
            .await?;
            return Err(EngineError::network(detail));
        }

        if let Some(expected) = info.size {
            if total != expected {
                return Err(EngineError::Other(format!(
                    "size mismatch: got {total}, expected {expected}"
                )));
            }
        }

        let iface_bytes = shared.iface_bytes.lock().expect("iface_bytes").clone();
        let stats = shared.iface_stats.lock().await;
        let interfaces = ifaces
            .iter()
            .map(|i| IfaceProgress {
                id: i.id.clone(),
                name: i.display_name.clone(),
                bytes: *iface_bytes.get(&i.id).unwrap_or(&0),
                bps: stats.get(&i.id).map(|s| s.bps.get()).unwrap_or(0.0),
                connections: 0,
            })
            .collect();
        drop(stats);

        sync_file(&shared.file)?;
        drop(shared);

        atomic_rename(&part, &final_path)?;
        let _ = std::fs::remove_file(&sidecar);

        let hash = if req.sha256.is_some() {
            Some(sha256_file(&final_path)?)
        } else {
            None
        };
        if let (Some(expected), Some(actual)) = (req.sha256.as_deref(), hash.as_deref()) {
            if expected.to_ascii_lowercase() != actual {
                return Err(EngineError::Checksum {
                    expected: expected.to_string(),
                    actual: actual.to_string(),
                });
            }
        }

        Ok(Completed {
            path: final_path,
            bytes: total,
            sha256: hash,
            interfaces,
        })
    }
}

async fn probe_with_fallback(
    tls: &TlsStack,
    ifaces: &[InterfaceInfo],
    preferred: &InterfaceInfo,
    url: &Url,
) -> Result<ProbeInfo> {
    match probe(preferred, url, tls).await {
        Ok(p) => Ok(p),
        Err(first) => {
            for iface in ifaces {
                if iface.id == preferred.id {
                    continue;
                }
                if let Ok(p) = probe(iface, url, tls).await {
                    return Ok(p);
                }
            }
            Err(first)
        }
    }
}

fn select_interfaces(req: &DownloadRequest) -> Result<Vec<InterfaceInfo>> {
    let all = list_interfaces()?;
    let egress = ipv4_egress_interface();
    let mut chosen = if req.interfaces.is_empty() {
        if ipv4_default_is_tunnel() {
            // Stay on the tunnel. Binding a physical NIC while a VPN owns
            // public routes either fails or leaks around the VPN.
            all.into_iter()
                .filter(|i| egress.as_deref() == Some(i.name.as_str()) && i.usable())
                .collect::<Vec<_>>()
        } else {
            all.into_iter()
                .filter(|i| i.usable() && !i.loopback && i.kind != crate::iface::InterfaceKind::Vpn)
                .collect::<Vec<_>>()
        }
    } else {
        let mut v = Vec::new();
        for id in &req.interfaces {
            v.push(find_interface(id)?);
        }
        v
    };
    chosen.retain(|i| {
        if i.metered_hint && !req.allow_metered {
            false
        } else {
            true
        }
    });
    if chosen.is_empty() {
        return Err(EngineError::Other(
            "no interfaces left after metered-consent filter".into(),
        ));
    }
    Ok(chosen)
}

fn validate_resume(state: &ResumeState, info: &ProbeInfo) -> Result<()> {
    if let (Some(a), Some(b)) = (state.total_size, info.size) {
        if a != b {
            return Err(EngineError::ValidatorMismatch {
                detail: format!("size changed from {a} to {b}"),
            });
        }
    }
    if strong_etag_changed(state.etag.as_deref(), info.etag.as_deref()) {
        return Err(EngineError::ValidatorMismatch {
            detail: "ETag changed".into(),
        });
    }
    if let (Some(a), Some(b)) = (&state.last_modified, &info.last_modified) {
        if a != b {
            return Err(EngineError::ValidatorMismatch {
                detail: "Last-Modified changed".into(),
            });
        }
    }
    Ok(())
}

async fn checkpoint_now(
    shared: &Shared,
    sidecar: &std::path::Path,
    url: &Url,
    info: &ProbeInfo,
    part: &std::path::Path,
    final_path: &std::path::Path,
    db_path: Option<&PathBuf>,
) -> Result<()> {
    sync_file(&shared.file)?;
    let state = {
        let mut table = shared.table.lock().expect("table");
        table.mark_written_from_pos();
        ResumeState {
            version: ResumeState::VERSION,
            url: url.clone(),
            final_url: Some(info.final_url.clone()),
            part_path: part.to_path_buf(),
            final_path: final_path.to_path_buf(),
            total_size: table.total(),
            etag: info.etag.clone(),
            last_modified: info.last_modified.clone(),
            resumable: info.ranges,
            segments: table.durable_states(),
        }
    };
    save_sidecar(sidecar, &state)?;
    if let Some(db) = db_path {
        let store = Store::open(db)?;
        store.upsert(&final_path.to_string_lossy(), &state)?;
    }
    Ok(())
}

async fn run_worker(
    id: u32,
    iface: InterfaceInfo,
    url: Url,
    tls: TlsStack,
    shared: Arc<Shared>,
    if_range: Option<String>,
    ranges: bool,
) {
    {
        let mut c = shared.iface_conns.lock().await;
        *c.entry(iface.id.clone()).or_insert(0) += 1;
    }
    let mut backoff = 0u32;
    let mut conn: Option<HttpConnection> = None;
    loop {
        if shared.stopping() {
            break;
        }
        let assignment = {
            let mut table = shared.table.lock().expect("table");
            if table.all_done() {
                None
            } else {
                table.acquire(id)
            }
        };
        let Some(asg) = assignment else {
            if shared.table.lock().expect("table").all_done() {
                break;
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
            continue;
        };

        let result = fetch_assignment(
            id,
            &iface,
            &url,
            &tls,
            &shared,
            &mut conn,
            asg.seg,
            asg.cursor,
            if_range.as_deref(),
            ranges,
        )
        .await;

        match result {
            Ok(()) => {
                backoff = 0;
            }
            Err(err) => {
                conn = None;
                {
                    let mut table = shared.table.lock().expect("table");
                    table.release(asg.seg, id);
                }
                {
                    let mut stats = shared.iface_stats.lock().await;
                    if let Some(s) = stats.get_mut(&iface.id) {
                        s.fail = (s.fail + 0.5).min(8.0);
                    }
                }
                shared.errors.lock().await.push(format!("{}: {err}", iface.name));
                if !err.is_transient() && !matches!(err, EngineError::Http { status: 416, .. }) {
                    // Keep going unless the error is clearly fatal for the whole job.
                    if matches!(
                        err,
                        EngineError::Http {
                            status: 401 | 403 | 404 | 410,
                            ..
                        } | EngineError::ValidatorMismatch { .. }
                    ) {
                        shared.stop.store(true, Ordering::Relaxed);
                        break;
                    }
                }
                backoff = backoff.saturating_add(1);
                let delay = Duration::from_millis((500u64 * 2u64.pow(backoff.min(6))).min(30_000));
                tokio::time::sleep(delay).await;
            }
        }
    }
    let mut c = shared.iface_conns.lock().await;
    if let Some(n) = c.get_mut(&iface.id) {
        *n = n.saturating_sub(1);
    }
}

async fn fetch_assignment(
    id: u32,
    iface: &InterfaceInfo,
    url: &Url,
    tls: &TlsStack,
    shared: &Shared,
    conn: &mut Option<HttpConnection>,
    seg: usize,
    mut cursor: u64,
    if_range: Option<&str>,
    ranges: bool,
) -> Result<()> {
    if conn.is_none() {
        let start = Instant::now();
        *conn = Some(HttpConnection::connect(iface, url, tls).await?);
        let rtt = start.elapsed().as_secs_f64() * 1000.0;
        let mut stats = shared.iface_stats.lock().await;
        if let Some(s) = stats.get_mut(&iface.id) {
            s.rtt_ms.update(rtt);
        }
    }
    let connection = conn.as_mut().unwrap();
    let end = shared.table.lock().expect("table").end_of(seg);
    let range = if ranges {
        Some((cursor, Some(end.saturating_sub(1))))
    } else {
        None
    };
    let head = connection
        .send_get(url, range, if ranges { if_range } else { None }, &[])
        .await?;

    if ranges {
        if head.status != 206 {
            *conn = None;
            return Err(EngineError::Http {
                status: head.status,
                message: "expected 206 for range request".into(),
            });
        }
        if let Some(start) = parse_content_range_start(head.header("content-range")) {
            if start != cursor {
                return Err(EngineError::network(format!(
                    "Content-Range start {start} != requested {cursor}"
                )));
            }
        }
    } else if head.status != 200 {
        return Err(EngineError::Http {
            status: head.status,
            message: "expected 200".into(),
        });
    }

    let started = Instant::now();
    let mut got = 0u64;
    let file = &shared.file;
    let iface_id = iface.id.clone();
    let body_result = connection
        .read_body(&head, |chunk| {
            // The callback cannot be async; we write synchronously via positioned I/O.
            // Rate limiting is applied after the body loop in smaller engines; here we
            // still honor a global cap by sleeping in the worker after each chunk via
            // a blocking-friendly path: the limiter is async, so we only record bytes
            // here and apply the cap outside. Chunks stay bounded by the HTTP reader.
            let mut table = shared.table.lock().expect("table");
            let (accept, stop) = table.advance(seg, id, cursor, chunk.len() as u64);
            drop(table);
            if accept > 0 {
                write_at(file, cursor, &chunk[..accept as usize])?;
                cursor += accept;
                got += accept;
                let mut bytes = shared.iface_bytes.lock().expect("iface_bytes");
                *bytes.entry(iface_id.clone()).or_insert(0) += accept;
            }
            if stop || shared.stopping() {
                Ok(false)
            } else {
                Ok(true)
            }
        })
        .await;

    shared.global_limit.acquire(got).await;

    match body_result {
        Ok(_) => {
            if ranges && cursor < shared.table.lock().expect("table").end_of(seg) {
                // The range was split under us; leftover unread bytes make this
                // keep-alive socket unsafe to reuse.
                *conn = None;
            }
            if !ranges {
            let mut table = shared.table.lock().expect("table");
                table.complete_unknown(seg);
            } else {
                let mut table = shared.table.lock().expect("table");
                if cursor >= table.end_of(seg) {
                    table.release(seg, id);
                }
            }
            let elapsed = started.elapsed().as_secs_f64().max(0.001);
            let mut stats = shared.iface_stats.lock().await;
            if let Some(s) = stats.get_mut(&iface.id) {
                s.bytes += got;
                s.bps.update(got as f64 / elapsed);
                s.fail *= 0.8;
            }
            Ok(())
        }
        Err(e) => {
            *conn = None;
            Err(e)
        }
    }
}
