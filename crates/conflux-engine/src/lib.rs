//! Conflux download engine.
//!
//! Interface-bound HTTP(S) downloads with dynamic range segmentation.
//! Torrent piece maps use the same chunk ranges.

pub mod bind;
pub mod checksum;
pub mod engine;
pub mod error;
pub mod ewma;
pub mod filename;
pub mod http;
pub mod iface;
pub mod limiter;
pub mod meter;
pub mod persist;
pub mod pieces;
pub mod scheduler;
pub mod segment;
pub mod storage;

pub use engine::{Completed, DownloadControl, DownloadRequest, Engine, IfaceProgress, ProgressSnapshot};
pub use meter::SpeedMeter;
pub use error::{EngineError, Result};
pub use iface::{ipv4_egress_interface, list_interfaces, InterfaceInfo, InterfaceKind};
pub use persist::{ResumeState, Store};
