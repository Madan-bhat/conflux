use std::net::{IpAddr, SocketAddr};
use std::time::Duration;

use conflux_engine::bind::connect_bound;
use conflux_engine::iface::{find_interface, list_interfaces};
use conflux_testserver::{ServerConfig, TestServer};
use tokio::io::{AsyncReadExt, AsyncWriteExt};

#[tokio::test]
async fn loopback_bind_reaches_loopback_origin() {
    let server = TestServer::start(ServerConfig {
        size: 1024,
        ..ServerConfig::default()
    })
    .await
    .unwrap();
    let lo = find_interface("lo0").unwrap();
    let mut stream = connect_bound(&lo, server.addr).await.unwrap();
    assert_eq!(stream.local_addr().unwrap().ip(), lo.ipv4().unwrap());
    stream
        .write_all(b"GET /file HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\n\r\n")
        .await
        .unwrap();
    let mut buf = vec![0u8; 64];
    let n = tokio::time::timeout(Duration::from_secs(5), stream.read(&mut buf))
        .await
        .unwrap()
        .unwrap();
    let head = String::from_utf8_lossy(&buf[..n]);
    assert!(head.starts_with("HTTP/1.1 200") || head.starts_with("HTTP/1.1 206"));
}

#[tokio::test]
async fn en0_bind_uses_en0_source_address() {
    let ifaces = list_interfaces().unwrap();
    let Some(en) = ifaces.iter().find(|i| i.name == "en0") else {
        eprintln!("en0 not present; skip");
        return;
    };
    let Some(en_ip) = en.ipv4() else {
        eprintln!("en0 has no IPv4; skip");
        return;
    };
    let server = TestServer::start(ServerConfig {
        bind: "0.0.0.0:0".parse().unwrap(),
        size: 1024,
        ..ServerConfig::default()
    })
    .await
    .unwrap();
    let dest = SocketAddr::from((en_ip, server.addr.port()));
    match tokio::time::timeout(Duration::from_secs(3), connect_bound(en, dest)).await {
        Ok(Ok(stream)) => {
            assert_eq!(stream.local_addr().unwrap().ip(), IpAddr::V4(en_ip));
        }
        Ok(Err(err)) => {
            panic!("en0 could not connect to its own LAN address {dest}: {err}");
        }
        Err(_) => panic!("en0 connect to {dest} timed out"),
    }
}
