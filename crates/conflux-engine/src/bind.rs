use std::io;
use std::net::{IpAddr, SocketAddr};
use std::os::fd::AsRawFd;
use std::time::Duration;

use socket2::{Domain, Protocol, SockAddr, Socket, Type};
use tokio::net::TcpStream;

use crate::error::{EngineError, Result};
use crate::iface::InterfaceInfo;

const CONNECT_TIMEOUT: Duration = Duration::from_secs(15);

/// Open a TCP connection that is pinned to `iface`.
pub async fn connect_bound(iface: &InterfaceInfo, remote: SocketAddr) -> Result<TcpStream> {
    let iface = iface.clone();
    tokio::task::spawn_blocking(move || connect_bound_blocking(&iface, remote))
        .await
        .map_err(|e| EngineError::network(e.to_string()))?
}

fn connect_bound_blocking(iface: &InterfaceInfo, remote: SocketAddr) -> Result<TcpStream> {
    let domain = match remote {
        SocketAddr::V4(_) => Domain::IPV4,
        SocketAddr::V6(_) => Domain::IPV6,
    };
    let socket = Socket::new(domain, Type::STREAM, Some(Protocol::TCP))
        .map_err(|e| EngineError::network(e.to_string()))?;
    socket
        .set_cloexec(true)
        .map_err(|e| EngineError::network(e.to_string()))?;
    socket
        .set_nodelay(true)
        .map_err(|e| EngineError::network(e.to_string()))?;

    bind_to_device(&socket, iface, remote.is_ipv6())?;

    let local = local_addr_for(iface, remote)?;
    socket
        .bind(&SockAddr::from(local))
        .map_err(|e| EngineError::network(format!("bind {} to {}: {e}", local, iface.name)))?;

    socket
        .set_nonblocking(false)
        .map_err(|e| EngineError::network(e.to_string()))?;
    socket
        .connect_timeout(&SockAddr::from(remote), CONNECT_TIMEOUT)
        .map_err(|e| EngineError::network(format!("connect {remote} via {}: {e}", iface.name)))?;
    socket
        .set_nonblocking(true)
        .map_err(|e| EngineError::network(e.to_string()))?;

    let std_stream: std::net::TcpStream = socket.into();
    TcpStream::from_std(std_stream).map_err(|e| EngineError::network(e.to_string()))
}

fn local_addr_for(iface: &InterfaceInfo, remote: SocketAddr) -> Result<SocketAddr> {
    match remote {
        SocketAddr::V4(_) => {
            let ip = iface.ipv4().ok_or_else(|| {
                EngineError::InterfaceUnavailable(format!("{} has no IPv4 address", iface.name))
            })?;
            Ok(SocketAddr::from((ip, 0)))
        }
        SocketAddr::V6(_) => {
            let ip = iface.ipv6().ok_or_else(|| {
                EngineError::InterfaceUnavailable(format!("{} has no IPv6 address", iface.name))
            })?;
            Ok(SocketAddr::from((ip, 0)))
        }
    }
}

fn bind_to_device(socket: &Socket, iface: &InterfaceInfo, ipv6: bool) -> Result<()> {
    #[cfg(target_os = "macos")]
    {
        macos_bound_if(socket, iface.index, ipv6)
    }
    #[cfg(target_os = "linux")]
    {
        linux_bind_device(socket, &iface.name)
    }
    #[cfg(not(any(target_os = "macos", target_os = "linux")))]
    {
        let _ = (socket, iface, ipv6);
        Err(EngineError::BindUnsupported)
    }
}

#[cfg(target_os = "macos")]
fn macos_bound_if(socket: &Socket, index: u32, ipv6: bool) -> Result<()> {
    let fd = socket.as_raw_fd();
    let idx = index as libc::c_uint;
    let rc = unsafe {
        if ipv6 {
            libc::setsockopt(
                fd,
                libc::IPPROTO_IPV6,
                libc::IPV6_BOUND_IF,
                &idx as *const _ as *const libc::c_void,
                std::mem::size_of_val(&idx) as libc::socklen_t,
            )
        } else {
            libc::setsockopt(
                fd,
                libc::IPPROTO_IP,
                libc::IP_BOUND_IF,
                &idx as *const _ as *const libc::c_void,
                std::mem::size_of_val(&idx) as libc::socklen_t,
            )
        }
    };
    if rc != 0 {
        return Err(EngineError::network(format!(
            "IP_BOUND_IF failed: {}",
            io::Error::last_os_error()
        )));
    }
    Ok(())
}

#[cfg(target_os = "linux")]
fn linux_bind_device(socket: &Socket, name: &str) -> Result<()> {
    let fd = socket.as_raw_fd();
    let mut buf = name.as_bytes().to_vec();
    buf.push(0);
    let rc = unsafe {
        libc::setsockopt(
            fd,
            libc::SOL_SOCKET,
            libc::SO_BINDTODEVICE,
            buf.as_ptr() as *const libc::c_void,
            buf.len() as libc::socklen_t,
        )
    };
    if rc != 0 {
        // Unprivileged bind may fail before kernel 5.7. Source address bind still runs.
        tracing::warn!(
            error = %io::Error::last_os_error(),
            iface = name,
            "SO_BINDTODEVICE failed; falling back to source-address bind"
        );
    }
    Ok(())
}

pub fn peer_family_supported(iface: &InterfaceInfo, ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(_) => iface.ipv4().is_some(),
        IpAddr::V6(_) => iface.ipv6().is_some(),
    }
}
