use std::path::PathBuf;

#[derive(Debug, thiserror::Error)]
pub enum EngineError {
    #[error("invalid URL: {0}")]
    InvalidUrl(String),
    #[error("unsupported URL scheme: {0}")]
    UnsupportedScheme(String),
    #[error("network error: {0}")]
    Network(String),
    #[error("TLS error: {0}")]
    Tls(String),
    #[error("HTTP {status}: {message}")]
    Http { status: u16, message: String },
    #[error("server does not support resume validators")]
    ValidatorMismatch { detail: String },
    #[error("disk error: {0}")]
    Disk(String),
    #[error("not enough disk space for {needed} bytes at {path}")]
    NoSpace { path: PathBuf, needed: u64 },
    #[error("interface {0} is not available")]
    InterfaceUnavailable(String),
    #[error("interface bind is not supported on this platform yet")]
    BindUnsupported,
    #[error("metered interface {0} requires explicit consent")]
    MeteredConsent(String),
    #[error("download cancelled")]
    Cancelled,
    #[error("download paused")]
    Paused,
    #[error("checksum mismatch: expected {expected}, got {actual}")]
    Checksum { expected: String, actual: String },
    #[error("{0}")]
    Other(String),
}

impl EngineError {
    pub fn network(msg: impl Into<String>) -> Self {
        Self::Network(msg.into())
    }

    pub fn is_transient(&self) -> bool {
        match self {
            Self::Network(_) | Self::Tls(_) => true,
            Self::Http { status, .. } => matches!(*status, 408 | 429 | 500 | 502 | 503 | 504),
            _ => false,
        }
    }
}

pub type Result<T> = std::result::Result<T, EngineError>;
