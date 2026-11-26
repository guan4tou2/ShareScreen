//! Read-only Windows adapter inventory; names never determine the protocol type.
use sharescreen_protocol::{NetworkAdapter, NetworkInventory};
use std::{
    net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr},
    ptr,
};
use windows_sys::Win32::{
    Foundation::{ERROR_BUFFER_OVERFLOW, ERROR_NO_DATA},
    NetworkManagement::{IpHelper::*, Ndis::IfOperStatusUp},
    Networking::WinSock::*,
};

unsafe fn label(p: *const u16) -> String {
    if p.is_null() {
        return String::new();
    }
    let mut n = 0;
    while n < 64 && unsafe { *p.add(n) } != 0 {
        n += 1;
    }
    String::from_utf16_lossy(unsafe { std::slice::from_raw_parts(p, n) })
}
unsafe fn address(a: &SOCKET_ADDRESS) -> Option<String> {
    if a.lpSockaddr.is_null() {
        return None;
    }
    let family = unsafe { (*a.lpSockaddr).sa_family };
    match family {
        AF_INET if a.iSockaddrLength as usize >= std::mem::size_of::<SOCKADDR_IN>() => {
            let a = unsafe { &*a.lpSockaddr.cast::<SOCKADDR_IN>() };
            let ip = Ipv4Addr::from(unsafe { a.sin_addr.S_un.S_addr }.to_ne_bytes());
            (!ip.is_loopback() && !ip.is_unspecified() && !ip.is_multicast())
                .then(|| ip.to_string())
        }
        AF_INET6 if a.iSockaddrLength as usize >= std::mem::size_of::<SOCKADDR_IN6>() => {
            let a = unsafe { &*a.lpSockaddr.cast::<SOCKADDR_IN6>() };
            let ip = Ipv6Addr::from(unsafe { a.sin6_addr.u.Byte });
            (!ip.is_loopback() && !ip.is_unspecified() && !ip.is_multicast()).then(|| {
                if ip.is_unicast_link_local() {
                    format!("{ip}%{}", unsafe { a.Anonymous.sin6_scope_id })
                } else {
                    ip.to_string()
                }
            })
        }
        _ => None,
    }
}
pub fn inventory(listeners: &[SocketAddr]) -> NetworkInventory {
    let mut size = 15_000u32;
    for _ in 0..3 {
        if size > 256 * 1024 {
            break;
        }
        // The structure's ABI alignment is 8; the backing allocation owns all returned pointers.
        let mut bytes = vec![0u64; (size as usize).div_ceil(8)];
        let head = bytes.as_mut_ptr().cast::<IP_ADAPTER_ADDRESSES_LH>();
        let result = unsafe {
            GetAdaptersAddresses(
                AF_UNSPEC as u32,
                GAA_FLAG_SKIP_ANYCAST | GAA_FLAG_SKIP_MULTICAST | GAA_FLAG_SKIP_DNS_SERVER,
                ptr::null(),
                head,
                &mut size,
            )
        };
        if result == ERROR_BUFFER_OVERFLOW {
            continue;
        }
        if result == ERROR_NO_DATA {
            return NetworkInventory {
                listeners: listeners.iter().map(ToString::to_string).collect(),
                ..Default::default()
            };
        }
        if result != 0 {
            return failed(listeners);
        }
        let mut adapters = Vec::new();
        let mut p = head;
        while !p.is_null() && adapters.len() < 16 {
            let a = unsafe { &*p };
            p = a.Next;
            if a.IfType == IF_TYPE_SOFTWARE_LOOPBACK {
                continue;
            }
            let mut ips = Vec::new();
            let mut unicast = a.FirstUnicastAddress;
            while !unicast.is_null() && ips.len() < 8 {
                let item = unsafe { &*unicast };
                unicast = item.Next;
                if item.DadState != IpDadStatePreferred {
                    continue;
                }
                if let Some(ip) = unsafe { address(&item.Address) } {
                    if !ips.contains(&ip) {
                        ips.push(ip);
                    }
                }
            }
            let friendly = unsafe { label(a.FriendlyName) };
            let description = unsafe { label(a.Description) };
            let name = if description.is_empty() {
                friendly
            } else {
                format!("{friendly} · {description}")
                    .chars()
                    .take(64)
                    .collect()
            };
            let rate = a.TransmitLinkSpeed.min(a.ReceiveLinkSpeed);
            adapters.push(NetworkAdapter {
                id: format!("luid-{}", unsafe { a.Luid.Value }),
                name,
                kind: match a.IfType {
                    IF_TYPE_IEEE80211 => "wifi",
                    IF_TYPE_ETHERNET_CSMACD => "ethernet",
                    _ => "other",
                }
                .into(),
                up: a.OperStatus == IfOperStatusUp,
                addresses: ips,
                link_speed_bps: (a.OperStatus == IfOperStatusUp && rate > 0 && rate < u64::MAX)
                    .then_some(rate),
            });
        }
        let report = NetworkInventory {
            adapters,
            listeners: listeners.iter().map(ToString::to_string).collect(),
            error: None,
        };
        return if report.valid() {
            report
        } else {
            failed(listeners)
        };
    }
    failed(listeners)
}
fn failed(listeners: &[SocketAddr]) -> NetworkInventory {
    NetworkInventory {
        listeners: listeners.iter().map(ToString::to_string).collect(),
        error: Some("adapter-inventory-unavailable".into()),
        ..Default::default()
    }
}
pub fn local_bind_available(bind: &SocketAddr, report: &NetworkInventory) -> bool {
    !bind.ip().is_unspecified()
        && !bind.ip().is_multicast()
        && bind.port() != 0
        && report.adapters.iter().any(|a| {
            a.up && a
                .addresses
                .iter()
                .any(|s| s.parse::<IpAddr>().ok() == Some(bind.ip()))
        })
}
/// Only explicit private/link-local IPv4 OS Wi-Fi/Ethernet adapters are auto-listened.
pub fn automatic_addresses(report: &NetworkInventory, port: u16) -> Vec<SocketAddr> {
    let mut addresses = report
        .adapters
        .iter()
        .filter(|a| a.up && ["wifi", "ethernet", "thunderbolt"].contains(&a.kind.as_str()))
        .flat_map(|a| a.addresses.iter())
        .filter_map(|s| s.parse::<Ipv4Addr>().ok())
        .filter(|ip| ip.is_private() || ip.is_link_local())
        .map(|ip| SocketAddr::new(IpAddr::V4(ip), port))
        .collect::<Vec<_>>();
    addresses.sort();
    addresses.dedup();
    addresses.truncate(8);
    addresses
}
