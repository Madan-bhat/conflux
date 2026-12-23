use std::collections::BTreeMap;
use std::ffi::CStr;
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};
use std::process::Command;

use serde::{Deserialize, Serialize};

use crate::error::{EngineError, Result};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum InterfaceKind {
    Loopback,
    Wifi,
    Ethernet,
    Usb,
    Vpn,
    Bridge,
    Other,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct InterfaceAddr {
    pub ip: IpAddr,
    pub prefix: u8,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct InterfaceInfo {
    pub id: String,
    pub name: String,
    pub display_name: String,
    pub kind: InterfaceKind,
    pub index: u32,
    pub addrs: Vec<InterfaceAddr>,
    pub up: bool,
    pub loopback: bool,
    pub metered_hint: bool,
}

impl InterfaceInfo {
    pub fn ipv4(&self) -> Option<Ipv4Addr> {
        self.addrs.iter().find_map(|a| match a.ip {
            IpAddr::V4(v) if !v.is_link_local() && !v.is_unspecified() => Some(v),
            _ => None,
        })
    }

    pub fn ipv6(&self) -> Option<Ipv6Addr> {
        self.addrs.iter().find_map(|a| match a.ip {
            IpAddr::V6(v) if !v.is_unicast_link_local() && !v.is_loopback() && !v.is_unspecified() => {
                Some(v)
            }
            IpAddr::V6(v) if self.loopback && v.is_loopback() => Some(v),
            _ => None,
        })
    }

    pub fn usable(&self) -> bool {
        self.up && (self.ipv4().is_some() || self.loopback)
    }
}

pub fn list_interfaces() -> Result<Vec<InterfaceInfo>> {
    let raw = read_ifaddrs()?;
    let labels = hardware_labels();
    let mut out: Vec<InterfaceInfo> = raw
        .into_iter()
        .filter(|iface| keep_interface(iface))
        .map(|mut iface| {
            if let Some(label) = labels.get(&iface.name) {
                iface.display_name = label.clone();
                iface.kind = classify_label(label, &iface.name);
            } else {
                iface.kind = classify_name(&iface.name);
            }
            iface.metered_hint = matches!(iface.kind, InterfaceKind::Usb);
            iface
        })
        .collect();
    out.sort_by(|a, b| a.name.cmp(&b.name));
    Ok(out)
}

pub fn find_interface(id: &str) -> Result<InterfaceInfo> {
    list_interfaces()?
        .into_iter()
        .find(|i| i.id == id || i.name == id)
        .ok_or_else(|| EngineError::InterfaceUnavailable(id.to_string()))
}

fn keep_interface(iface: &InterfaceInfo) -> bool {
    if !iface.up {
        return false;
    }
    if iface.loopback {
        return true;
    }
    if skip_name(&iface.name) {
        return false;
    }
    if iface.ipv4().is_some() {
        return true;
    }
    // Keep a tunnel that owns public IPv4 even before its address is parsed
    // as a normal LAN address.
    iface.kind == InterfaceKind::Vpn && iface.up && iface.addrs.iter().any(|a| a.ip.is_ipv4())
}

fn skip_name(name: &str) -> bool {
    let n = name.to_ascii_lowercase();
    n.starts_with("awdl")
        || n.starts_with("llw")
        || n.starts_with("nan")
        || n.starts_with("anpi")
        || n.starts_with("gif")
        || n.starts_with("stf")
        || n.starts_with("ap")
}

fn classify_name(name: &str) -> InterfaceKind {
    let n = name.to_ascii_lowercase();
    if n.starts_with("lo") {
        InterfaceKind::Loopback
    } else if n.starts_with("utun") || n.starts_with("tun") || n.starts_with("wg") {
        InterfaceKind::Vpn
    } else if n.starts_with("wl") || n.starts_with("wlan") {
        InterfaceKind::Wifi
    } else if n.starts_with("usb") || n.starts_with("enx") || n.starts_with("feth") {
        InterfaceKind::Usb
    } else if n.starts_with("bridge") || n.starts_with("br") {
        InterfaceKind::Bridge
    } else if n.starts_with("en") || n.starts_with("eth") {
        InterfaceKind::Ethernet
    } else {
        InterfaceKind::Other
    }
}

fn classify_label(label: &str, name: &str) -> InterfaceKind {
    let l = label.to_ascii_lowercase();
    if l.contains("wi-fi") || l.contains("wifi") || l.contains("wlan") || l.contains("airport") {
        InterfaceKind::Wifi
    } else if l.contains("iphone") || l.contains("ipad") || l.contains("usb") || l.contains("rndis")
    {
        InterfaceKind::Usb
    } else if l.contains("ethernet") || l.contains("lan") || l.contains("thunderbolt") {
        InterfaceKind::Ethernet
    } else if l.contains("bridge") {
        InterfaceKind::Bridge
    } else {
        classify_name(name)
    }
}

fn hardware_labels() -> BTreeMap<String, String> {
    let mut map = BTreeMap::new();
    #[cfg(target_os = "macos")]
    {
        if let Ok(output) = Command::new("networksetup")
            .arg("-listallhardwareports")
            .output()
        {
            if output.status.success() {
                let text = String::from_utf8_lossy(&output.stdout);
                let mut port = None;
                for line in text.lines() {
                    if let Some(rest) = line.split_once(':') {
                        let key = rest.0.trim();
                        let val = rest.1.trim();
                        if key.to_ascii_lowercase().contains("device")
                            || val.chars().all(|c| c.is_ascii_alphanumeric()) && val.starts_with("en")
                        {
                            if let Some(p) = port.take() {
                                map.insert(val.to_string(), p);
                            }
                        } else if !val.is_empty() {
                            port = Some(val.to_string());
                        }
                    }
                }
            }
        }
    }
    map
}

fn read_ifaddrs() -> Result<Vec<InterfaceInfo>> {
    unsafe {
        let mut head: *mut libc::ifaddrs = std::ptr::null_mut();
        if libc::getifaddrs(&mut head) != 0 {
            return Err(EngineError::network("getifaddrs failed"));
        }
        let mut map: BTreeMap<String, InterfaceInfo> = BTreeMap::new();
        let mut cur = head;
        while !cur.is_null() {
            let ifa = &*cur;
            cur = ifa.ifa_next;
            if ifa.ifa_name.is_null() {
                continue;
            }
            let name = CStr::from_ptr(ifa.ifa_name).to_string_lossy().into_owned();
            let flags = ifa.ifa_flags as i32;
            let up = flags & libc::IFF_UP != 0;
            let loopback = flags & libc::IFF_LOOPBACK != 0;
            let index = libc::if_nametoindex(ifa.ifa_name);
            let entry = map.entry(name.clone()).or_insert_with(|| InterfaceInfo {
                id: name.clone(),
                name: name.clone(),
                display_name: name.clone(),
                kind: classify_name(&name),
                index,
                addrs: Vec::new(),
                up,
                loopback,
                metered_hint: false,
            });
            entry.up |= up;
            if ifa.ifa_addr.is_null() {
                continue;
            }
            let family = (*ifa.ifa_addr).sa_family as i32;
            if family == libc::AF_INET {
                let addr = &*(ifa.ifa_addr as *const libc::sockaddr_in);
                let ip = Ipv4Addr::from(u32::from_be(addr.sin_addr.s_addr));
                let prefix = prefix_from_mask_v4(ifa.ifa_netmask);
                if ip.is_link_local() {
                    continue;
                }
                entry.addrs.push(InterfaceAddr {
                    ip: IpAddr::V4(ip),
                    prefix,
                });
            } else if family == libc::AF_INET6 {
                let addr = &*(ifa.ifa_addr as *const libc::sockaddr_in6);
                let ip = Ipv6Addr::from(addr.sin6_addr.s6_addr);
                if ip.is_unicast_link_local() {
                    continue;
                }
                entry.addrs.push(InterfaceAddr {
                    ip: IpAddr::V6(ip),
                    prefix: 64,
                });
            }
        }
        libc::freeifaddrs(head);
        Ok(map.into_values().collect())
    }
}

fn prefix_from_mask_v4(mask: *mut libc::sockaddr) -> u8 {
    if mask.is_null() {
        return 32;
    }
    unsafe {
        let m = &*(mask as *const libc::sockaddr_in);
        u32::from_be(m.sin_addr.s_addr).count_ones() as u8
    }
}

/// Interface that currently carries public IPv4 traffic.
///
/// macOS VPNs often leave `default` on Wi-Fi and install `0/1` + `128.0/1`
/// on a `utun`. Looking up a public address catches that case.
pub fn ipv4_egress_interface() -> Option<String> {
    #[cfg(target_os = "macos")]
    {
        if let Ok(output) = Command::new("route").args(["-n", "get", "1.1.1.1"]).output() {
            let text = String::from_utf8_lossy(&output.stdout);
            for line in text.lines() {
                let line = line.trim();
                if let Some(iface) = line.strip_prefix("interface:") {
                    return Some(iface.trim().to_string());
                }
            }
        }
        None
    }
    #[cfg(not(target_os = "macos"))]
    {
        None
    }
}

/// True when public IPv4 traffic leaves through a tunnel.
pub fn ipv4_default_is_tunnel() -> bool {
    ipv4_egress_interface()
        .map(|iface| iface.starts_with("utun") || iface.starts_with("ipsec") || iface.starts_with("tun"))
        .unwrap_or(false)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lists_loopback() {
        let list = list_interfaces().unwrap();
        assert!(list.iter().any(|i| i.loopback && i.ipv4() == Some(Ipv4Addr::LOCALHOST)));
    }
}
