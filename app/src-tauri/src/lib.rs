use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Instant, SystemTime, UNIX_EPOCH};

use conflux_engine::persist::load_sidecar;
use conflux_engine::storage::{part_path, sidecar_path};
use conflux_engine::{
    list_interfaces, DownloadControl, DownloadRequest, Engine, EngineError, IfaceProgress,
    InterfaceInfo, ProgressSnapshot, SpeedMeter,
};
use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Emitter, Manager, State};
use tauri_plugin_dialog::DialogExt;
use tokio::sync::{watch, Mutex};
use url::Url;
use uuid::Uuid;

mod torrent;
use torrent::{looks_like_torrent, read_progress, saved_piece_map, wait_tick, TorrentHub};

#[derive(Debug, Clone, Serialize, Deserialize)]
struct Job {
    id: String,
    url: String,
    dest_dir: String,
    filename: Option<String>,
    path: Option<String>,
    connections: usize,
    interfaces: Vec<String>,
    allow_metered: bool,
    sha256: Option<String>,
    state: String,
    downloaded: u64,
    total: Option<u64>,
    bps: f64,
    connections_live: usize,
    error: Option<String>,
    file_sha256: Option<String>,
    iface: Vec<IfaceProgress>,
    /// Live ranges as `(start, pos, end)`. Several ranges moving at once means
    /// the file is being fetched as parallel chunks.
    #[serde(default)]
    segments: Vec<(u64, u64, u64)>,
    #[serde(default)]
    kind: String,
    #[serde(default)]
    network_note: Option<String>,
    #[serde(default)]
    info_hash: Option<String>,
    #[serde(default)]
    piece_length: Option<u64>,
    #[serde(default)]
    pieces_have: u32,
    #[serde(default)]
    pieces_total: u32,
    #[serde(default)]
    pieces_active: u32,
    created_at: u64,
}

#[derive(Debug, Deserialize)]
struct StartArgs {
    url: String,
    dest_dir: String,
    filename: Option<String>,
    connections: usize,
    interfaces: Vec<String>,
    allow_metered: bool,
    sha256: Option<String>,
}

struct AppState {
    engine: Engine,
    jobs: Mutex<Vec<Job>>,
    controls: Mutex<HashMap<String, DownloadControl>>,
    torrents: TorrentHub,
    store_path: PathBuf,
}

fn now_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

fn home_dir() -> PathBuf {
    std::env::var_os("HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("."))
}

fn default_dest() -> PathBuf {
    let project = PathBuf::from("/Users/madanbhat/Documents/conflux/downloads");
    if project.is_dir() {
        project
    } else {
        home_dir().join("Downloads")
    }
}

fn support_dir() -> PathBuf {
    home_dir().join("Library/Application Support/Conflux")
}

fn load_jobs(path: &Path) -> Vec<Job> {
    let Ok(bytes) = std::fs::read(path) else {
        return Vec::new();
    };
    serde_json::from_slice(&bytes).unwrap_or_default()
}

fn save_jobs(path: &Path, jobs: &[Job]) -> Result<(), String> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    }
    let json = serde_json::to_vec_pretty(jobs).map_err(|e| e.to_string())?;
    let tmp = path.with_extension("json.tmp");
    std::fs::write(&tmp, json).map_err(|e| e.to_string())?;
    std::fs::rename(&tmp, path).map_err(|e| e.to_string())?;
    Ok(())
}

fn downloaded_from_sidecar(segments: &[conflux_engine::segment::SegmentState]) -> u64 {
    segments.iter().map(|s| s.pos.saturating_sub(s.start)).sum()
}

fn recover_jobs(dest: &Path, existing: &mut Vec<Job>) {
    let Ok(entries) = std::fs::read_dir(dest) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        let name = path.file_name().and_then(|s| s.to_str()).unwrap_or("");
        if !name.ends_with(".confluxpart.json") {
            continue;
        }
        let Ok(state) = load_sidecar(&path) else {
            continue;
        };
        // A sidecar that was written in the last few seconds is still owned by a
        // live download, including the CLI. Leave it alone so the UI cannot start
        // a second writer on the same part file.
        if let Ok(meta) = std::fs::metadata(&path) {
            if let Ok(modified) = meta.modified() {
                if modified.elapsed().map(|d| d.as_secs() < 8).unwrap_or(false) {
                    continue;
                }
            }
        }
        let final_path = state.final_path.to_string_lossy().into_owned();
        let filename = state
            .final_path
            .file_name()
            .map(|s| s.to_string_lossy().into_owned());
        if existing.iter().any(|j| {
            j.path.as_deref() == Some(final_path.as_str())
                || (j.dest_dir == dest.to_string_lossy()
                    && j.filename.as_deref() == filename.as_deref())
        }) {
            continue;
        }
        if state.final_path.exists() {
            continue;
        }
        existing.push(Job {
            id: Uuid::new_v4().to_string(),
            url: state.url.to_string(),
            dest_dir: dest.to_string_lossy().into_owned(),
            filename,
            path: Some(final_path),
            connections: 16,
            interfaces: Vec::new(),
            allow_metered: true,
            sha256: None,
            state: "paused".into(),
            downloaded: downloaded_from_sidecar(&state.segments),
            total: state.total_size,
            bps: 0.0,
            connections_live: 0,
            error: None,
            file_sha256: None,
            iface: Vec::new(),
            segments: state.segments.iter().map(|s| (s.start, s.pos, s.end)).collect(),
            kind: "http".into(),
            network_note: None,
            info_hash: None,
            piece_length: None,
            pieces_have: 0,
            pieces_total: 0,
            pieces_active: 0,
            created_at: now_secs(),
        });
    }
}

async fn persist(state: &AppState) -> Result<(), String> {
    let jobs = state.jobs.lock().await;
    save_jobs(&state.store_path, &jobs)
}

async fn emit_jobs(app: &AppHandle, state: &AppState) {
    let jobs = state.jobs.lock().await.clone();
    let _ = app.emit("jobs", jobs);
}

fn apply_torrent_progress(job: &mut Job, progress: &torrent::TorrentProgress, paused: bool) {
    job.downloaded = progress.downloaded;
    job.total = progress.total.or(job.total);
    job.bps = if paused { 0.0 } else { progress.bps };
    job.connections_live = if paused { 0 } else { progress.peers };
    if !progress.segments.is_empty() {
        job.segments = progress.segments.clone();
    }
    if !progress.info_hash.is_empty() {
        job.info_hash = Some(progress.info_hash.clone());
    }
    if progress.piece_length.is_some() {
        job.piece_length = progress.piece_length;
        job.pieces_have = progress.pieces_have;
        job.pieces_total = progress.pieces_total;
        job.pieces_active = if paused { 0 } else { progress.pieces_active };
    }
    if !paused {
        job.state = if progress.finished {
            "completed".into()
        } else {
            progress.state.clone()
        };
    }
    if let Some(name) = progress.name.clone() {
        job.filename = Some(name.clone());
        job.path = Some(
            Path::new(&job.dest_dir)
                .join(name)
                .to_string_lossy()
                .into_owned(),
        );
    }
    if let Some(err) = progress.error.clone() {
        job.state = "failed".into();
        job.error = Some(err);
    }
}

fn restore_torrent_chunks(job: &mut Job) {
    if job.kind != "torrent" && !looks_like_torrent(&job.url) {
        return;
    }
    let persist_dir = support_dir().join("rqbit");
    let Some(map) = saved_piece_map(&job.url, &persist_dir) else {
        return;
    };
    if map.segments.is_empty() {
        return;
    }
    job.kind = "torrent".into();
    job.segments = map.segments;
    job.info_hash = map.info_hash;
    job.piece_length = map.piece_length;
    job.pieces_have = map.pieces_have;
    job.pieces_total = map.pieces_total;
    job.pieces_active = 0;
    if job.total.is_none() {
        job.total = map.total;
    }
}

fn apply_progress(job: &mut Job, snap: &ProgressSnapshot) {
    job.downloaded = snap.downloaded;
    job.total = snap.total;
    job.bps = snap.bps;
    job.connections_live = snap.connections;
    job.iface = snap.interfaces.clone();
    job.segments = snap.segments.clone();
    if matches!(
        job.state.as_str(),
        "queued" | "starting" | "downloading" | "finishing"
    ) {
        job.state = snap.state.clone();
    }
}

#[tauri::command]
fn default_download_dir() -> String {
    default_dest().to_string_lossy().into_owned()
}

#[tauri::command]
fn list_networks() -> Result<Vec<InterfaceInfo>, String> {
    list_interfaces().map_err(|e| e.to_string())
}

#[tauri::command]
async fn list_jobs(state: State<'_, Arc<AppState>>) -> Result<Vec<Job>, String> {
    Ok(state.jobs.lock().await.clone())
}

#[tauri::command]
async fn choose_folder(app: AppHandle) -> Result<Option<String>, String> {
    let (tx, rx) = tokio::sync::oneshot::channel();
    app.dialog().file().pick_folder(move |folder| {
        let _ = tx.send(folder);
    });
    let picked = rx.await.map_err(|e| e.to_string())?;
    Ok(picked.and_then(|p| p.into_path().ok().map(|path| path.to_string_lossy().into_owned())))
}

#[tauri::command]
fn open_path(path: String) -> Result<(), String> {
    let target = PathBuf::from(path);
    let open = if target.is_file() {
        target
            .parent()
            .map(Path::to_path_buf)
            .unwrap_or(target)
    } else if target.exists() {
        target
    } else {
        target
            .parent()
            .map(Path::to_path_buf)
            .unwrap_or(target)
    };
    std::process::Command::new("open")
        .arg(open)
        .status()
        .map_err(|e| e.to_string())?;
    Ok(())
}

#[tauri::command]
async fn start_download(
    app: AppHandle,
    state: State<'_, Arc<AppState>>,
    args: StartArgs,
) -> Result<Job, String> {
    let raw = args.url.trim().to_string();
    let torrent = looks_like_torrent(&raw);
    let url = if torrent {
        raw.clone()
    } else {
        let parsed = Url::parse(&raw).map_err(|e| e.to_string())?;
        if parsed.scheme() != "http" && parsed.scheme() != "https" {
            return Err("use an http(s) URL, a magnet link, or a .torrent file".into());
        }
        parsed.to_string()
    };
    let dest = PathBuf::from(args.dest_dir.trim());
    if dest.as_os_str().is_empty() {
        return Err("choose a download folder".into());
    }
    std::fs::create_dir_all(&dest).map_err(|e| e.to_string())?;

    let filename = args
        .filename
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty());
    let path = filename
        .as_ref()
        .map(|name| dest.join(name).to_string_lossy().into_owned());

    let job = Job {
        id: Uuid::new_v4().to_string(),
        url,
        dest_dir: dest.to_string_lossy().into_owned(),
        filename,
        path,
        connections: args.connections.clamp(1, 32),
        interfaces: args.interfaces,
        allow_metered: args.allow_metered,
        sha256: args
            .sha256
            .map(|s| s.trim().to_ascii_lowercase())
            .filter(|s| !s.is_empty()),
        state: "queued".into(),
        downloaded: 0,
        total: None,
        bps: 0.0,
        connections_live: 0,
        error: None,
        file_sha256: None,
        iface: Vec::new(),
        segments: Vec::new(),
        kind: if torrent { "torrent".into() } else { "http".into() },
        network_note: None,
        info_hash: None,
        piece_length: None,
        pieces_have: 0,
        pieces_total: 0,
        pieces_active: 0,
        created_at: now_secs(),
    };
    {
        let mut jobs = state.jobs.lock().await;
        jobs.insert(0, job.clone());
    }
    persist(&state).await?;
    emit_jobs(&app, &state).await;
    spawn_job(app, state.inner().clone(), job.id.clone());
    Ok(job)
}

#[tauri::command]
async fn resume_job(
    app: AppHandle,
    state: State<'_, Arc<AppState>>,
    id: String,
) -> Result<(), String> {
    {
        let mut jobs = state.jobs.lock().await;
        let job = jobs
            .iter_mut()
            .find(|j| j.id == id)
            .ok_or_else(|| "job not found".to_string())?;
        if job.state == "downloading" || job.state == "starting" {
            return Ok(());
        }
    }
    // A paused torrent loop exits on its own control flag. Starting another
    // loop before that exit lets the old loop pause the torrent again and
    // drop the new control.
    if let Some(control) = state.controls.lock().await.get(&id).cloned() {
        if !control.is_paused() && !control.is_cancelled() {
            return Ok(());
        }
        for _ in 0..40 {
            if !state.controls.lock().await.contains_key(&id) {
                break;
            }
            tokio::time::sleep(std::time::Duration::from_millis(50)).await;
        }
        if state.controls.lock().await.contains_key(&id) {
            return Err("download is still stopping".into());
        }
    }
    {
        let mut jobs = state.jobs.lock().await;
        let job = jobs
            .iter_mut()
            .find(|j| j.id == id)
            .ok_or_else(|| "job not found".to_string())?;
        if job.state == "downloading" || job.state == "starting" {
            return Ok(());
        }
        job.state = "queued".into();
        job.error = None;
        job.bps = 0.0;
    }
    persist(&state).await?;
    emit_jobs(&app, &state).await;
    spawn_job(app, state.inner().clone(), id);
    Ok(())
}

#[tauri::command]
async fn pause_job(
    app: AppHandle,
    state: State<'_, Arc<AppState>>,
    id: String,
) -> Result<(), String> {
    let torrent_job = {
        let jobs = state.jobs.lock().await;
        jobs.iter()
            .any(|job| job.id == id && (job.kind == "torrent" || looks_like_torrent(&job.url)))
    };
    if torrent_job || state.torrents.handle(&id).await.is_some() {
        if let Some(control) = state.controls.lock().await.get(&id) {
            control.pause();
        }
        if state.torrents.handle(&id).await.is_some() {
            state.torrents.pause(&id).await?;
        }
        {
            let mut jobs = state.jobs.lock().await;
            if let Some(job) = jobs.iter_mut().find(|j| j.id == id) {
                job.state = "paused".into();
                job.bps = 0.0;
                job.connections_live = 0;
            }
        }
        persist(&state).await?;
        emit_jobs(&app, &state).await;
        return Ok(());
    }
    let controls = state.controls.lock().await;
    let control = controls
        .get(&id)
        .ok_or_else(|| "download is not running".to_string())?;
    control.pause();
    Ok(())
}

#[tauri::command]
async fn cancel_job(
    app: AppHandle,
    state: State<'_, Arc<AppState>>,
    id: String,
) -> Result<(), String> {
    let running = {
        let controls = state.controls.lock().await;
        if let Some(control) = controls.get(&id) {
            control.cancel();
            true
        } else {
            false
        }
    };
    if running {
        let _ = state.torrents.forget(&id).await;
        return Ok(());
    }
    let _ = state.torrents.forget(&id).await;
    {
        let mut jobs = state.jobs.lock().await;
        if let Some(job) = jobs.iter_mut().find(|j| j.id == id) {
            job.state = "cancelled".into();
            job.bps = 0.0;
        }
    }
    persist(&state).await?;
    emit_jobs(&app, &state).await;
    Ok(())
}

#[tauri::command]
async fn remove_job(
    app: AppHandle,
    state: State<'_, Arc<AppState>>,
    id: String,
) -> Result<(), String> {
    {
        let controls = state.controls.lock().await;
        if controls.contains_key(&id) || state.torrents.handle(&id).await.is_some() {
            return Err("pause or cancel the download before removing it".into());
        }
    }
    {
        let mut jobs = state.jobs.lock().await;
        jobs.retain(|j| j.id != id);
    }
    persist(&state).await?;
    emit_jobs(&app, &state).await;
    Ok(())
}

fn spawn_job(app: AppHandle, state: Arc<AppState>, id: String) {
    tauri::async_runtime::spawn(async move {
        if let Err(err) = run_job(app.clone(), state.clone(), id.clone()).await {
            {
                let mut jobs = state.jobs.lock().await;
                if let Some(job) = jobs.iter_mut().find(|j| j.id == id) {
                    job.state = "failed".into();
                    job.error = Some(err);
                    job.bps = 0.0;
                }
            }
            let _ = persist(&state).await;
            emit_jobs(&app, &state).await;
        }
        state.controls.lock().await.remove(&id);
    });
}

async fn run_job(app: AppHandle, state: Arc<AppState>, id: String) -> Result<(), String> {
    let job = {
        let jobs = state.jobs.lock().await;
        jobs.iter()
            .find(|j| j.id == id)
            .cloned()
            .ok_or_else(|| "job not found".to_string())?
    };

    if job.kind == "torrent" || looks_like_torrent(&job.url) {
        return run_torrent(app, state, id, job).await;
    }

    let url = Url::parse(&job.url).map_err(|e| e.to_string())?;
    let mut req = DownloadRequest::new(url, PathBuf::from(&job.dest_dir));
    req.filename = job.filename.clone();
    req.connections = job.connections;
    req.interfaces = job.interfaces.clone();
    req.allow_metered = job.allow_metered;
    req.sha256 = job.sha256.clone();
    req.resume = true;
    req.db_path = Some(support_dir().join("conflux.db"));

    let control = DownloadControl::new();
    state
        .controls
        .lock()
        .await
        .insert(id.clone(), control.clone());

    {
        let mut jobs = state.jobs.lock().await;
        if let Some(job) = jobs.iter_mut().find(|j| j.id == id) {
            job.state = "starting".into();
            job.error = None;
        }
    }
    emit_jobs(&app, &state).await;

    let (tx, mut rx) = watch::channel(ProgressSnapshot {
        downloaded: 0,
        total: None,
        bps: 0.0,
        connections: 0,
        interfaces: vec![],
        segments: vec![],
        state: "starting".into(),
    });
    let progress_app = app.clone();
    let progress_state = state.clone();
    let progress_id = id.clone();
    let progress_task = tauri::async_runtime::spawn(async move {
        while rx.changed().await.is_ok() {
            let snap = rx.borrow().clone();
            {
                let mut jobs = progress_state.jobs.lock().await;
                if let Some(job) = jobs.iter_mut().find(|j| j.id == progress_id) {
                    apply_progress(job, &snap);
                    sync_job_from_sidecar(job);
                }
            }
            emit_jobs(&progress_app, &progress_state).await;
        }
    });

    let result = state
        .engine
        .download_with_control(req, tx, control)
        .await;
    progress_task.abort();

    match result {
        Ok(done) => {
            {
                let mut jobs = state.jobs.lock().await;
                if let Some(job) = jobs.iter_mut().find(|j| j.id == id) {
                    job.state = "completed".into();
                    job.path = Some(done.path.to_string_lossy().into_owned());
                    job.filename = done
                        .path
                        .file_name()
                        .map(|s| s.to_string_lossy().into_owned());
                    job.downloaded = done.bytes;
                    job.total = Some(done.bytes);
                    job.bps = 0.0;
                    job.connections_live = 0;
                    job.file_sha256 = done.sha256;
                    job.iface = done.interfaces;
                    job.error = None;
                }
            }
        }
        Err(EngineError::Paused) => {
            refresh_paused(&state, &id, "paused").await;
        }
        Err(EngineError::Cancelled) => {
            refresh_paused(&state, &id, "cancelled").await;
        }
        Err(err) => {
            {
                let mut jobs = state.jobs.lock().await;
                if let Some(job) = jobs.iter_mut().find(|j| j.id == id) {
                    job.state = "failed".into();
                    job.error = Some(err.to_string());
                    job.bps = 0.0;
                    job.connections_live = 0;
                }
            }
        }
    }
    persist(&state).await?;
    emit_jobs(&app, &state).await;
    Ok(())
}

fn sync_job_from_sidecar(job: &mut Job) {
    let dest = PathBuf::from(&job.dest_dir);
    let name = job.filename.clone().or_else(|| {
        job.path.as_ref().and_then(|p| {
            Path::new(p)
                .file_name()
                .map(|s| s.to_string_lossy().into_owned())
        })
    });
    let Some(name) = name else {
        return;
    };
    let final_path = dest.join(name);
    let sidecar = sidecar_path(&part_path(&final_path));
    if let Ok(resume) = load_sidecar(&sidecar) {
        job.path = Some(resume.final_path.to_string_lossy().into_owned());
        job.downloaded = downloaded_from_sidecar(&resume.segments);
        job.total = resume.total_size;
        job.segments = resume
            .segments
            .iter()
            .map(|s| (s.start, s.pos, s.end))
            .collect();
    }
}

async fn refresh_paused(state: &AppState, id: &str, label: &str) {
    let mut jobs = state.jobs.lock().await;
    let Some(job) = jobs.iter_mut().find(|j| j.id == id) else {
        return;
    };
    job.state = label.into();
    job.bps = 0.0;
    job.connections_live = 0;
    for iface in &mut job.iface {
        iface.bps = 0.0;
        iface.connections = 0;
    }
    if job.kind != "torrent" {
        sync_job_from_sidecar(job);
    }
}

async fn wait_until_stopped(state: &AppState, id: &str) -> Result<(), String> {
    for _ in 0..200 {
        if !state.controls.lock().await.contains_key(id) {
            return Ok(());
        }
        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
    }
    if state.controls.lock().await.contains_key(id) {
        return Err("download is still stopping".into());
    }
    Ok(())
}

#[tauri::command]
async fn set_job_interfaces(
    app: AppHandle,
    state: State<'_, Arc<AppState>>,
    id: String,
    interfaces: Vec<String>,
) -> Result<(), String> {
    let interfaces: Vec<String> = interfaces
        .into_iter()
        .map(|name| name.trim().to_string())
        .filter(|name| !name.is_empty())
        .collect();
    if interfaces.is_empty() {
        return Err("select at least one network".into());
    }

    let (was_running, torrent) = {
        let jobs = state.jobs.lock().await;
        let job = jobs
            .iter()
            .find(|job| job.id == id)
            .ok_or_else(|| "job not found".to_string())?;
        if job.state == "completed" {
            return Err("a finished download keeps the networks it used".into());
        }
        let running = matches!(job.state.as_str(), "queued" | "starting" | "downloading" | "finishing");
        (running, job.kind == "torrent" || looks_like_torrent(&job.url))
    };

    if was_running {
        pause_job(app.clone(), state.clone(), id.clone()).await?;
        wait_until_stopped(&state, &id).await?;
    }

    if torrent {
        let wanted = torrent::torrent_device(&interfaces);
        let bound = state.torrents.bound_device_name().await;
        if state.torrents.other_handle_count(&id).await > 0 && bound.is_some() && wanted != bound {
            return Err(format!(
                "another torrent is using {}. Pause it before moving this download to a different network.",
                bound.unwrap_or_default()
            ));
        }
        state.torrents.release_for_rebind(&id).await?;
    }

    {
        let mut jobs = state.jobs.lock().await;
        let job = jobs
            .iter_mut()
            .find(|job| job.id == id)
            .ok_or_else(|| "job not found".to_string())?;
        job.interfaces = interfaces;
        job.iface.clear();
        if torrent {
            let device = torrent::torrent_device(&job.interfaces).unwrap_or_else(|| "default route".into());
            job.network_note = Some(format!(
                "Torrent peers use {device}. A torrent session binds to one network, so Wi-Fi and the phone are not combined for this job."
            ));
        }
        if !was_running && job.state != "cancelled" && job.state != "failed" {
            job.state = "paused".into();
        }
    }
    persist(&state).await?;
    emit_jobs(&app, &state).await;

    if was_running {
        resume_job(app, state, id).await?;
    }
    Ok(())
}

#[tauri::command]
async fn choose_torrent(app: AppHandle) -> Result<Option<String>, String> {
    let (tx, rx) = tokio::sync::oneshot::channel();
    app.dialog()
        .file()
        .add_filter("Torrent", &["torrent"])
        .pick_file(move |file| {
            let _ = tx.send(file);
        });
    let picked = rx.await.map_err(|e| e.to_string())?;
    Ok(picked.and_then(|p| p.into_path().ok().map(|path| path.to_string_lossy().into_owned())))
}

async fn run_torrent(
    app: AppHandle,
    state: Arc<AppState>,
    id: String,
    job: Job,
) -> Result<(), String> {
    let control = DownloadControl::new();
    state
        .controls
        .lock()
        .await
        .insert(id.clone(), control.clone());
    {
        let mut jobs = state.jobs.lock().await;
        if let Some(job) = jobs.iter_mut().find(|j| j.id == id) {
            job.state = "starting".into();
            job.kind = "torrent".into();
            job.error = None;
        }
    }
    emit_jobs(&app, &state).await;

    let persist_dir = support_dir().join("rqbit");
    let (handle, device) = state
        .torrents
        .add(
            &id,
            &job.url,
            Path::new(&job.dest_dir),
            &job.interfaces,
            persist_dir,
        )
        .await?;
    {
        let mut jobs = state.jobs.lock().await;
        if let Some(job) = jobs.iter_mut().find(|j| j.id == id) {
            job.network_note = Some(format!(
                "Torrent peers use {device}. A torrent session binds to one network, so Wi-Fi and the phone are not combined for this job."
            ));
            if job.filename.is_none() {
                job.filename = handle.name();
            }
            if let Some(name) = job.filename.clone() {
                job.path = Some(Path::new(&job.dest_dir).join(name).to_string_lossy().into_owned());
            }
        }
    }

    let mut ticks = 0u32;
    let mut speed = SpeedMeter::new();
    loop {
        if control.is_cancelled() {
            let _ = state.torrents.forget(&id).await;
            let mut jobs = state.jobs.lock().await;
            if let Some(job) = jobs.iter_mut().find(|j| j.id == id) {
                job.state = "cancelled".into();
                job.bps = 0.0;
                job.connections_live = 0;
            }
            break;
        }
        if control.is_paused() {
            let _ = state.torrents.pause(&id).await;
            let session = state.torrents.session().await;
            let progress = read_progress(&handle, session.as_ref());
            let mut jobs = state.jobs.lock().await;
            if let Some(job) = jobs.iter_mut().find(|j| j.id == id) {
                apply_torrent_progress(job, &progress, true);
                job.state = "paused".into();
                job.bps = 0.0;
                job.connections_live = 0;
                job.pieces_active = 0;
            }
            break;
        }

        let session = state.torrents.session().await;
        let mut progress = read_progress(&handle, session.as_ref());
        speed.observe(progress.downloaded);
        progress.bps = speed.read(Instant::now());
        {
            let mut jobs = state.jobs.lock().await;
            if let Some(job) = jobs.iter_mut().find(|j| j.id == id) {
                apply_torrent_progress(job, &progress, false);
            }
        }
        emit_jobs(&app, &state).await;
        if progress.finished || progress.error.is_some() {
            break;
        }
        wait_tick().await;
        if ticks % 5 == 0 {
            let _ = persist(&state).await;
        }
        ticks += 1;
    }
    persist(&state).await?;
    emit_jobs(&app, &state).await;
    Ok(())
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    let store_path = support_dir().join("jobs.json");
    let dest = default_dest();
    let mut jobs = load_jobs(&store_path);
    recover_jobs(&dest, &mut jobs);
    let mut seen = std::collections::HashSet::new();
    jobs.retain(|job| {
        let key = format!(
            "{}:{}",
            job.dest_dir,
            job.filename.clone().unwrap_or_default()
        );
        if job.filename.is_none() {
            return true;
        }
        seen.insert(key)
    });
    for job in &mut jobs {
        if job.state == "downloading" || job.state == "starting" || job.state == "queued" {
            job.state = "paused".into();
            job.bps = 0.0;
            job.connections_live = 0;
        }
        if matches!(job.state.as_str(), "paused" | "cancelled" | "failed") {
            job.bps = 0.0;
            job.connections_live = 0;
            for iface in &mut job.iface {
                iface.bps = 0.0;
                iface.connections = 0;
            }
            if job.kind != "torrent" {
                sync_job_from_sidecar(job);
            }
        }
        if job.kind == "torrent" || looks_like_torrent(&job.url) {
            restore_torrent_chunks(job);
        }
    }
    let _ = save_jobs(&store_path, &jobs);

    let state = Arc::new(AppState {
        engine: Engine::new().expect("engine"),
        jobs: Mutex::new(jobs),
        controls: Mutex::new(HashMap::new()),
        torrents: TorrentHub::new(),
        store_path,
    });

    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .manage(state)
        .invoke_handler(tauri::generate_handler![
            default_download_dir,
            list_networks,
            list_jobs,
            choose_folder,
            choose_torrent,
            open_path,
            start_download,
            resume_job,
            pause_job,
            cancel_job,
            remove_job,
            set_job_interfaces
        ])
        .setup(|app| {
            let handle = app.handle().clone();
            let state = app.state::<Arc<AppState>>().inner().clone();
            tauri::async_runtime::spawn(async move {
                emit_jobs(&handle, &state).await;
            });
            Ok(())
        })
        .run(tauri::generate_context!())
        .expect("error while running Conflux");
}
