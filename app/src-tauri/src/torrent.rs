use std::collections::HashMap;
use std::net::SocketAddr;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use conflux_engine::ipv4_egress_interface;
use conflux_engine::pieces::{have_from_bitfield, piece_counts, segments_from_pieces};
use librqbit::{
    dht::DhtPersistenceConfig, AddTorrent, AddTorrentOptions, Api, DhtSessionConfig, ListenerOptions,
    Session, SessionOptions, SessionPersistenceConfig, TorrentStatsState,
};
use tokio::sync::Mutex;

pub type TorrentHandle = Arc<librqbit::ManagedTorrent>;

pub struct TorrentHub {
    session: Mutex<Option<Arc<Session>>>,
    device: Mutex<Option<String>>,
    handles: Mutex<HashMap<String, TorrentHandle>>,
}

impl TorrentHub {
    pub fn new() -> Self {
        Self {
            session: Mutex::new(None),
            device: Mutex::new(None),
            handles: Mutex::new(HashMap::new()),
        }
    }

    pub async fn handle(&self, job_id: &str) -> Option<TorrentHandle> {
        self.handles.lock().await.get(job_id).cloned()
    }

    pub async fn session(&self) -> Option<Arc<Session>> {
        self.session.lock().await.clone()
    }

    async fn ensure_session(
        &self,
        output: &Path,
        device: Option<String>,
        persist_dir: PathBuf,
    ) -> Result<Arc<Session>, String> {
        let mut slot = self.session.lock().await;
        if let Some(session) = slot.as_ref() {
            return Ok(session.clone());
        }
        std::fs::create_dir_all(output).map_err(|e| e.to_string())?;
        std::fs::create_dir_all(&persist_dir).map_err(|e| e.to_string())?;
        let session = Session::new_with_opts(
            output.to_path_buf(),
            SessionOptions {
                bind_device_name: device.clone(),
                fastresume: true,
                client_name_and_version: Some("Conflux".into()),
                dht: Some(DhtSessionConfig {
                    persistence: Some(DhtPersistenceConfig {
                        config_filename: Some(persist_dir.join("dht.json")),
                        ..DhtPersistenceConfig::default()
                    }),
                    ..DhtSessionConfig::default()
                }),
                persistence: Some(SessionPersistenceConfig::Json {
                    folder: Some(persist_dir.clone()),
                }),
                listen: Some(ListenerOptions {
                    listen_addr: SocketAddr::from(([0, 0, 0, 0], 0)),
                    ..ListenerOptions::default()
                }),
                ipv4_only: true,
                ..SessionOptions::default()
            },
        )
        .await
        .map_err(|e| format!("could not start the torrent session: {e:#}"))?;
        // Session persistence restores every remembered torrent. Keep those
        // paused until a Conflux job claims them, so a restart cannot resume
        // a download the user left paused.
        let restored: Vec<TorrentHandle> = session.with_torrents(|torrents| {
            torrents.map(|(_, handle)| handle.clone()).collect()
        });
        for handle in restored {
            if !handle.is_paused() {
                let _ = session.pause(&handle).await;
            }
        }
        *self.device.lock().await = device;
        *slot = Some(session.clone());
        Ok(session)
    }

    pub async fn add(
        &self,
        job_id: &str,
        source: &str,
        output: &Path,
        interfaces: &[String],
        persist_dir: PathBuf,
    ) -> Result<(TorrentHandle, String), String> {
        if let Some(handle) = self.handle(job_id).await {
            if let Some(session) = self.session().await {
                if handle.is_paused() {
                    session
                        .unpause(&handle)
                        .await
                        .map_err(|e| format!("could not resume torrent: {e:#}"))?;
                }
            }
            return Ok((handle, self.bound_device().await));
        }

        let device = torrent_device(interfaces);
        let session = self
            .ensure_session(output, device, persist_dir)
            .await?;
        let add = torrent_source(source)?;
        let response = session
            .add_torrent(
                add,
                Some(AddTorrentOptions {
                    overwrite: true,
                    output_folder: Some(output.to_string_lossy().into_owned()),
                    ..AddTorrentOptions::default()
                }),
            )
            .await
            .map_err(|e| format!("could not add torrent: {e:#}"))?;
        let handle = response
            .into_handle()
            .ok_or_else(|| "torrent metadata was listed but not started".to_string())?;
        if handle.is_paused() {
            session
                .unpause(&handle)
                .await
                .map_err(|e| format!("could not start torrent: {e:#}"))?;
        }
        self.handles
            .lock()
            .await
            .insert(job_id.to_string(), handle.clone());
        Ok((handle, self.bound_device().await))
    }

    async fn bound_device(&self) -> String {
        self.device
            .lock()
            .await
            .clone()
            .unwrap_or_else(|| "default route".into())
    }

    pub async fn pause(&self, job_id: &str) -> Result<(), String> {
        let handle = self
            .handle(job_id)
            .await
            .ok_or_else(|| "torrent is not running".to_string())?;
        let session = self
            .session()
            .await
            .ok_or_else(|| "torrent session is not running".to_string())?;
        if handle.is_paused() {
            return Ok(());
        }
        session
            .pause(&handle)
            .await
            .map_err(|e| format!("could not pause torrent: {e:#}"))
    }

    /// Drop this torrent and, when nothing else is using the session, stop the
    /// session so the next start can bind a different network device.
    pub async fn release_for_rebind(&self, job_id: &str) -> Result<(), String> {
        self.forget(job_id).await?;
        if !self.handles.lock().await.is_empty() {
            return Ok(());
        }
        let session = self.session.lock().await.take();
        *self.device.lock().await = None;
        if let Some(session) = session {
            session.stop().await;
        }
        Ok(())
    }

    pub async fn bound_device_name(&self) -> Option<String> {
        self.device.lock().await.clone()
    }

    pub async fn other_handle_count(&self, job_id: &str) -> usize {
        self.handles
            .lock()
            .await
            .keys()
            .filter(|id| id.as_str() != job_id)
            .count()
    }

    pub async fn forget(&self, job_id: &str) -> Result<(), String> {
        let Some(handle) = self.handles.lock().await.remove(job_id) else {
            return Ok(());
        };
        if let Some(session) = self.session().await {
            session
                .delete(librqbit::api::TorrentIdOrHash::Id(handle.id()), false)
                .await
                .map_err(|e| format!("could not stop torrent: {e:#}"))?;
        }
        Ok(())
    }
}

pub fn looks_like_torrent(input: &str) -> bool {
    let value = input.trim();
    if value.starts_with("magnet:") {
        return true;
    }
    let lower = value.to_ascii_lowercase();
    if lower.ends_with(".torrent") {
        return true;
    }
    Path::new(value)
        .extension()
        .and_then(|ext| ext.to_str())
        .is_some_and(|ext| ext.eq_ignore_ascii_case("torrent"))
}

fn torrent_source(source: &str) -> Result<AddTorrent<'static>, String> {
    let path = Path::new(source);
    if path.is_file() {
        let bytes = std::fs::read(path).map_err(|e| format!("could not read torrent file: {e}"))?;
        return Ok(AddTorrent::from_bytes(bytes));
    }
    if source.starts_with("magnet:") || source.starts_with("http://") || source.starts_with("https://")
    {
        return Ok(AddTorrent::from_url(source.to_string()));
    }
    Err("paste a magnet link, a .torrent URL, or choose a .torrent file".into())
}

/// librqbit binds one session to one network device. Prefer the only selected
/// interface, otherwise the current IPv4 egress interface when it is selected.
pub fn torrent_device(interfaces: &[String]) -> Option<String> {
    if interfaces.len() == 1 {
        return Some(interfaces[0].clone());
    }
    if let Some(egress) = ipv4_egress_interface() {
        if interfaces.iter().any(|name| name == &egress) {
            return Some(egress);
        }
    }
    interfaces.first().cloned()
}

pub struct TorrentProgress {
    pub name: Option<String>,
    pub downloaded: u64,
    pub total: Option<u64>,
    pub bps: f64,
    pub peers: usize,
    pub finished: bool,
    pub error: Option<String>,
    pub state: String,
    pub info_hash: String,
    pub piece_length: Option<u64>,
    pub pieces_have: u32,
    pub pieces_total: u32,
    pub pieces_active: u32,
    pub segments: Vec<(u64, u64, u64)>,
}

pub fn read_progress(handle: &TorrentHandle, session: Option<&Arc<Session>>) -> TorrentProgress {
    let stats = handle.stats();
    let (bps, peers) = stats
        .live
        .as_ref()
        .map(|live| {
            (
                live.download_speed.mbps * 1024.0 * 1024.0,
                live.snapshot.peer_stats.live as usize,
            )
        })
        .unwrap_or((0.0, 0));
    let state = match stats.state {
        TorrentStatsState::Initializing { .. } => "starting",
        TorrentStatsState::Live => "downloading",
        TorrentStatsState::Paused => "paused",
        TorrentStatsState::Error => "failed",
    };
    let chunks = session
        .and_then(|session| piece_map(session, handle).ok())
        .unwrap_or_default();
    TorrentProgress {
        name: handle.name(),
        downloaded: stats.progress_bytes,
        total: (stats.total_bytes > 0).then_some(stats.total_bytes),
        bps,
        peers,
        finished: stats.finished,
        error: stats.error,
        state: state.into(),
        info_hash: format!("{:?}", handle.info_hash()),
        piece_length: chunks.piece_length,
        pieces_have: chunks.pieces_have,
        pieces_total: chunks.pieces_total,
        pieces_active: chunks.pieces_active,
        segments: chunks.segments,
    }
}

#[derive(Default)]
pub struct PieceMap {
    pub piece_length: Option<u64>,
    pub pieces_have: u32,
    pub pieces_total: u32,
    pub pieces_active: u32,
    pub segments: Vec<(u64, u64, u64)>,
    pub info_hash: Option<String>,
    pub total: Option<u64>,
}

fn piece_map(session: &Arc<Session>, handle: &TorrentHandle) -> Result<PieceMap, String> {
    let (total, piece_length, pieces) = handle
        .with_metadata(|meta| {
            let lengths = meta.lengths();
            (
                lengths.total_length(),
                lengths.default_piece_length() as u64,
                lengths.total_pieces(),
            )
        })
        .map_err(|e| e.to_string())?;
    let api = Api::new(session.clone(), None);
    let (bits, bit_len) = api
        .api_dump_haves(librqbit::api::TorrentIdOrHash::Id(handle.id()))
        .map_err(|e| format!("{e:?}"))?;
    let pieces = pieces.min(bit_len);
    let mut have = Vec::with_capacity(pieces as usize);
    for index in 0..pieces as usize {
        have.push(bits.get(index).map(|bit| *bit).unwrap_or(false));
    }
    Ok(map_from_have(
        total,
        piece_length,
        &have,
        &[],
        format!("{:?}", handle.info_hash()),
    ))
}

fn map_from_have(
    total: u64,
    piece_length: u64,
    have: &[bool],
    inflight: &[u32],
    info_hash: String,
) -> PieceMap {
    let pieces = if piece_length == 0 {
        0
    } else {
        total.div_ceil(piece_length) as u32
    };
    let (pieces_have, pieces_active) = piece_counts(have, inflight, pieces);
    PieceMap {
        piece_length: Some(piece_length),
        pieces_have,
        pieces_total: pieces,
        pieces_active,
        segments: segments_from_pieces(total, piece_length, have, inflight),
        info_hash: Some(info_hash),
        total: Some(total),
    }
}

/// Rebuild the chunk map from the saved have bitfield after a restart, before
/// the torrent session is running again.
pub fn saved_piece_map(source: &str, persist_dir: &Path) -> Option<PieceMap> {
    let (info_hash, total, piece_length, pieces) = torrent_geometry(source, persist_dir)?;
    let bitv = persist_dir.join(format!("{info_hash}.bitv"));
    let bytes = std::fs::read(bitv).ok()?;
    let have = have_from_bitfield(&bytes, pieces);
    Some(map_from_have(total, piece_length, &have, &[], info_hash))
}

fn torrent_geometry(source: &str, persist_dir: &Path) -> Option<(String, u64, u64, u32)> {
    let bytes = torrent_bytes(source, persist_dir)?;
    let meta = librqbit::torrent_from_bytes(&bytes).ok()?;
    let info = &meta.info.data;
    let piece_length = info.piece_length as u64;
    if piece_length == 0 {
        return None;
    }
    let total = if let Some(length) = info.length {
        length
    } else {
        info.files
            .as_ref()?
            .iter()
            .map(|file| file.length)
            .sum()
    };
    let pieces = total.div_ceil(piece_length) as u32;
    Some((format!("{:?}", meta.info_hash), total, piece_length, pieces))
}

fn torrent_bytes(source: &str, persist_dir: &Path) -> Option<Vec<u8>> {
    let path = Path::new(source);
    if path.is_file() {
        return std::fs::read(path).ok();
    }
    if let Some(hash) = info_hash_from_magnet(source) {
        let saved = persist_dir.join(format!("{hash}.torrent"));
        if saved.is_file() {
            return std::fs::read(saved).ok();
        }
    }
    if source.starts_with("http://") || source.starts_with("https://") {
        let name = source.rsplit('/').next().unwrap_or(source);
        let saved = persist_dir.join(name);
        if saved.is_file() {
            return std::fs::read(saved).ok();
        }
    }
    None
}

fn info_hash_from_magnet(source: &str) -> Option<String> {
    let marker = "xt=urn:btih:";
    let start = source.find(marker)? + marker.len();
    let hash = source[start..]
        .split('&')
        .next()?
        .trim()
        .to_ascii_lowercase();
    if hash.len() == 40 && hash.chars().all(|c| c.is_ascii_hexdigit()) {
        Some(hash)
    } else {
        None
    }
}

pub async fn wait_tick() {
    tokio::time::sleep(Duration::from_millis(400)).await;
}
