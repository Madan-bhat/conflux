use std::path::{Path, PathBuf};

use rusqlite::{params, Connection};
use serde::{Deserialize, Serialize};
use url::Url;

use crate::error::{EngineError, Result};
use crate::segment::SegmentState;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ResumeState {
    pub version: u32,
    pub url: Url,
    pub final_url: Option<Url>,
    pub part_path: PathBuf,
    pub final_path: PathBuf,
    pub total_size: Option<u64>,
    pub etag: Option<String>,
    pub last_modified: Option<String>,
    pub resumable: bool,
    pub segments: Vec<SegmentState>,
}

impl ResumeState {
    pub const VERSION: u32 = 1;
}

pub fn save_sidecar(path: &Path, state: &ResumeState) -> Result<()> {
    let json = serde_json::to_vec_pretty(state).map_err(|e| EngineError::Other(e.to_string()))?;
    let tmp = path.with_extension("json.tmp");
    std::fs::write(&tmp, json).map_err(|e| EngineError::Disk(e.to_string()))?;
    std::fs::rename(&tmp, path).map_err(|e| EngineError::Disk(e.to_string()))?;
    Ok(())
}

pub fn load_sidecar(path: &Path) -> Result<ResumeState> {
    let bytes = std::fs::read(path).map_err(|e| EngineError::Disk(e.to_string()))?;
    serde_json::from_slice(&bytes).map_err(|e| EngineError::Other(e.to_string()))
}

pub struct Store {
    conn: Connection,
}

impl Store {
    pub fn open(path: &Path) -> Result<Self> {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent).map_err(|e| EngineError::Disk(e.to_string()))?;
        }
        let conn = Connection::open(path).map_err(|e| EngineError::Other(e.to_string()))?;
        conn.pragma_update(None, "journal_mode", "WAL")
            .map_err(|e| EngineError::Other(e.to_string()))?;
        conn.pragma_update(None, "synchronous", "NORMAL")
            .map_err(|e| EngineError::Other(e.to_string()))?;
        conn.execute_batch(
            "CREATE TABLE IF NOT EXISTS jobs (
                id TEXT PRIMARY KEY,
                url TEXT NOT NULL,
                dest TEXT NOT NULL,
                state_json TEXT NOT NULL,
                updated_at INTEGER NOT NULL
            );",
        )
        .map_err(|e| EngineError::Other(e.to_string()))?;
        Ok(Self { conn })
    }

    pub fn upsert(&self, id: &str, state: &ResumeState) -> Result<()> {
        let json = serde_json::to_string(state).map_err(|e| EngineError::Other(e.to_string()))?;
        self.conn
            .execute(
                "INSERT INTO jobs(id, url, dest, state_json, updated_at)
                 VALUES (?1, ?2, ?3, ?4, strftime('%s','now'))
                 ON CONFLICT(id) DO UPDATE SET
                    url=excluded.url,
                    dest=excluded.dest,
                    state_json=excluded.state_json,
                    updated_at=excluded.updated_at",
                params![
                    id,
                    state.url.as_str(),
                    state.final_path.to_string_lossy(),
                    json
                ],
            )
            .map_err(|e| EngineError::Other(e.to_string()))?;
        Ok(())
    }

    pub fn load(&self, id: &str) -> Result<Option<ResumeState>> {
        let mut stmt = self
            .conn
            .prepare("SELECT state_json FROM jobs WHERE id = ?1")
            .map_err(|e| EngineError::Other(e.to_string()))?;
        let mut rows = stmt
            .query(params![id])
            .map_err(|e| EngineError::Other(e.to_string()))?;
        if let Some(row) = rows.next().map_err(|e| EngineError::Other(e.to_string()))? {
            let json: String = row.get(0).map_err(|e| EngineError::Other(e.to_string()))?;
            let state = serde_json::from_str(&json).map_err(|e| EngineError::Other(e.to_string()))?;
            Ok(Some(state))
        } else {
            Ok(None)
        }
    }
}
