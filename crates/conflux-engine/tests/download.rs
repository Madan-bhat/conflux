use std::time::Duration;

use conflux_engine::{checksum::sha256_file, DownloadRequest, Engine};
use conflux_testserver::{pattern_sha256, ServerConfig, TestServer};
use tempfile::tempdir;
use url::Url;

async fn origin(size: u64, throttle: u64) -> TestServer {
    TestServer::start(ServerConfig {
        size,
        throttle,
        ranges: true,
        seed: 7,
        ..ServerConfig::default()
    })
    .await
    .unwrap()
}

#[tokio::test]
async fn single_connection_matches_origin_hash() {
    let size = 512 * 1024;
    let server = origin(size, 0).await;
    let dir = tempdir().unwrap();
    let engine = Engine::new().unwrap();
    let mut req = DownloadRequest::new(Url::parse(&server.url()).unwrap(), dir.path().to_path_buf());
    req.connections = 1;
    req.interfaces = vec!["lo0".into()];
    req.filename = Some("one.bin".into());
    let done = engine.download(req).await.unwrap();
    let hash = sha256_file(&done.path).unwrap();
    assert_eq!(hash, pattern_sha256(7, size));
}

#[tokio::test]
async fn multi_connection_dynamic_split_matches_origin_hash() {
    let size = 2 * 1024 * 1024;
    let server = origin(size, 256 * 1024).await;
    let dir = tempdir().unwrap();
    let engine = Engine::new().unwrap();
    let mut req = DownloadRequest::new(Url::parse(&server.url()).unwrap(), dir.path().to_path_buf());
    req.connections = 8;
    req.interfaces = vec!["lo0".into()];
    req.filename = Some("multi.bin".into());
    let done = tokio::time::timeout(Duration::from_secs(60), engine.download(req))
        .await
        .expect("timed out")
        .unwrap();
    let hash = sha256_file(&done.path).unwrap();
    assert_eq!(hash, pattern_sha256(7, size));
}

#[tokio::test]
async fn no_range_falls_back_to_single_stream() {
    let size = 128 * 1024;
    let server = TestServer::start(ServerConfig {
        size,
        ranges: false,
        seed: 3,
        ..ServerConfig::default()
    })
    .await
    .unwrap();
    let dir = tempdir().unwrap();
    let engine = Engine::new().unwrap();
    let mut req = DownloadRequest::new(Url::parse(&server.url()).unwrap(), dir.path().to_path_buf());
    req.connections = 8;
    req.interfaces = vec!["lo0".into()];
    req.filename = Some("norange.bin".into());
    let done = engine.download(req).await.unwrap();
    assert_eq!(sha256_file(&done.path).unwrap(), pattern_sha256(3, size));
}

#[tokio::test]
async fn resume_after_partial_state() {
    let size = 1024 * 1024;
    let server = origin(size, 0).await;
    let dir = tempdir().unwrap();
    let dest = dir.path().join("resume.bin");
    let part = dir.path().join("resume.bin.confluxpart");
    let sidecar = dir.path().join("resume.bin.confluxpart.json");

    // First download a full file, then simulate a partial by rewriting state.
    let engine = Engine::new().unwrap();
    let mut req = DownloadRequest::new(Url::parse(&server.url()).unwrap(), dir.path().to_path_buf());
    req.connections = 4;
    req.interfaces = vec!["lo0".into()];
    req.filename = Some("resume.bin".into());
    engine.download(req).await.unwrap();
    assert!(dest.exists());

    // Recreate a half-finished part file from the completed bytes.
    let bytes = std::fs::read(&dest).unwrap();
    std::fs::write(&part, &bytes).unwrap();
    std::fs::remove_file(&dest).unwrap();
    let state = serde_json::json!({
        "version": 1,
        "url": server.url(),
        "final_url": server.url(),
        "part_path": part,
        "final_path": dest,
        "total_size": size,
        "etag": format!("\"seed-7-size-{size}\""),
        "last_modified": "Tue, 22 Dec 2026 00:00:00 GMT",
        "resumable": true,
        "segments": [
            {"start": 0, "pos": size / 2, "end": size / 2},
            {"start": size / 2, "pos": size / 2, "end": size}
        ]
    });
    std::fs::write(&sidecar, serde_json::to_vec_pretty(&state).unwrap()).unwrap();

    let mut req = DownloadRequest::new(Url::parse(&server.url()).unwrap(), dir.path().to_path_buf());
    req.connections = 4;
    req.interfaces = vec!["lo0".into()];
    req.filename = Some("resume.bin".into());
    req.resume = true;
    let done = engine.download(req).await.unwrap();
    assert_eq!(sha256_file(&done.path).unwrap(), pattern_sha256(7, size));
}
