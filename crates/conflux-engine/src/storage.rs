use std::fs::{File, OpenOptions};
use std::io;
use std::path::{Path, PathBuf};

use crate::error::{EngineError, Result};

pub fn part_path(final_path: &Path) -> PathBuf {
    let mut name = final_path
        .file_name()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_else(|| "download".into());
    name.push_str(".confluxpart");
    final_path.with_file_name(name)
}

pub fn sidecar_path(part: &Path) -> PathBuf {
    let mut name = part
        .file_name()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_else(|| "download.confluxpart".into());
    name.push_str(".json");
    part.with_file_name(name)
}

pub fn create_part_file(path: &Path, size: Option<u64>) -> Result<File> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).map_err(|e| EngineError::Disk(e.to_string()))?;
    }
    if let Some(size) = size.filter(|s| *s > 0) {
        check_space(path, size)?;
    }
    let file = OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(true)
        .open(path)
        .map_err(|e| map_disk(e, path))?;
    if let Some(size) = size.filter(|s| *s > 0) {
        file.set_len(size).map_err(|e| map_disk(e, path))?;
    }
    Ok(file)
}

pub fn open_part_file(path: &Path) -> Result<File> {
    OpenOptions::new()
        .read(true)
        .write(true)
        .open(path)
        .map_err(|e| map_disk(e, path))
}

pub fn write_at(file: &File, offset: u64, data: &[u8]) -> Result<()> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::FileExt;
        file.write_all_at(data, offset)
            .map_err(|e| EngineError::Disk(e.to_string()))
    }
    #[cfg(not(unix))]
    {
        let _ = (file, offset, data);
        Err(EngineError::Disk(
            "positional writes are not implemented on this platform yet".into(),
        ))
    }
}

pub fn sync_file(file: &File) -> Result<()> {
    file.sync_all()
        .map_err(|e| EngineError::Disk(e.to_string()))
}

pub fn atomic_rename(from: &Path, to: &Path) -> Result<()> {
    std::fs::rename(from, to).map_err(|e| EngineError::Disk(e.to_string()))
}

fn check_space(path: &Path, needed: u64) -> Result<()> {
    let dir = path.parent().unwrap_or(path);
    if let Some(avail) = available_bytes(dir) {
        if avail < needed {
            return Err(EngineError::NoSpace {
                path: dir.to_path_buf(),
                needed,
            });
        }
    }
    Ok(())
}

fn available_bytes(path: &Path) -> Option<u64> {
    #[cfg(unix)]
    {
        use std::ffi::CString;
        use std::os::unix::ffi::OsStrExt;
        let c = CString::new(path.as_os_str().as_bytes()).ok()?;
        unsafe {
            let mut s: libc::statvfs = std::mem::zeroed();
            if libc::statvfs(c.as_ptr(), &mut s) != 0 {
                return None;
            }
            Some(s.f_bavail as u64 * s.f_frsize as u64)
        }
    }
    #[cfg(not(unix))]
    {
        let _ = path;
        None
    }
}

fn map_disk(err: io::Error, path: &Path) -> EngineError {
    if err.raw_os_error() == Some(libc::ENOSPC) {
        EngineError::NoSpace {
            path: path.to_path_buf(),
            needed: 0,
        }
    } else {
        EngineError::Disk(err.to_string())
    }
}
