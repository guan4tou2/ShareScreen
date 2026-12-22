//! One-shot DNS-SD lookup. Only the TLS pin authorizes the selected peer.
use super::{dns_name, name, SERVICE};
use std::net::Ipv4Addr;

fn query() -> Vec<u8> {
    let mut q = vec![0x53, 0x53, 0, 0, 0, 1, 0, 0, 0, 0, 0, 0];
    name(&mut q, SERVICE);
    q.extend_from_slice(&[0, 12, 0, 1]);
    q
}

fn matches(packet: &[u8], fp: &str, source: Ipv4Addr) -> Option<bool> {
    if packet.len() < 12
        || packet.len() > 9000
        || packet[2] & 0xfa != 0x80
        || packet[3] & 15 != 0
        || fp.len() != 64
        || !fp.bytes().all(|b| b.is_ascii_hexdigit())
        || !(source.is_private() || source.is_link_local())
    {
        return None;
    }
    let word = |i: usize| u16::from_be_bytes([packet[i], packet[i + 1]]) as usize;
    let mut pos = 12;
    if word(4) > 16 {
        return None;
    }
    for _ in 0..word(4) {
        dns_name(packet, &mut pos, 0)?;
        pos += 4;
    }
    let n = word(6) + word(8) + word(10);
    if n > 128 {
        return None;
    }
    let mut ptr = Vec::new();
    let mut txt = Vec::new();
    let mut srv = Vec::new();
    for _ in 0..n {
        let owner = dns_name(packet, &mut pos, 0)?;
        let h = packet.get(pos..pos + 10)?;
        let kind = word(pos);
        let size = word(pos + 8);
        pos += 10;
        let data = packet.get(pos..pos + size)?;
        if h[3] == 1 && h[2] & 127 == 0 && h[4..8] != [0; 4] {
            match kind {
                12 if owner == SERVICE => {
                    let mut off = pos;
                    let instance = dns_name(packet, &mut off, 0)?;
                    if off == pos + size {
                        ptr.push(instance)
                    }
                }
                33 if data.len() >= 7 && data[4..6] == 53001u16.to_be_bytes() => srv.push(owner),
                16 => {
                    let mut rest = data;
                    let mut found = false;
                    let mut bound = true;
                    while let Some((&length, body)) = rest.split_first() {
                        let item = body.get(..length as usize)?;
                        if let Some(value) = item.strip_prefix(b"fp=") {
                            found = value.eq_ignore_ascii_case(fp.as_bytes())
                        }
                        if let Some(value) = item.strip_prefix(b"ip=") {
                            bound = value == source.to_string().as_bytes()
                        }
                        rest = &body[length as usize..];
                    }
                    if found && bound {
                        txt.push(owner)
                    }
                }
                _ => {}
            }
        }
        pos += size;
    }
    Some(
        ptr.iter()
            .any(|s| s.ends_with(&format!(".{SERVICE}")) && txt.contains(s) && srv.contains(s)),
    )
}

#[cfg(windows)]
pub const WAIT_SECS: u64 = 15;
#[cfg(windows)]
pub fn find(fp: &str, cancel: &std::sync::atomic::AtomicBool) -> Option<Ipv4Addr> {
    use socket2::{Domain, Protocol, Socket, Type};
    use std::{
        net::{IpAddr, SocketAddr, UdpSocket},
        time::{Duration, Instant},
    };
    let report = crate::network::inventory(&[]);
    let mut sockets = Vec::new();
    for addr in crate::network::automatic_addresses(&report, 0) {
        let IpAddr::V4(ip) = addr.ip() else { continue };
        let Ok(s) = Socket::new(Domain::IPV4, Type::DGRAM, Some(Protocol::UDP)) else {
            continue;
        };
        if s.bind(&addr.into()).is_err()
            || s.set_multicast_if_v4(&ip).is_err()
            || s.set_multicast_ttl_v4(255).is_err()
            || s.set_nonblocking(true).is_err()
        {
            continue;
        }
        let wired = report
            .adapters
            .iter()
            .any(|a| a.kind != "wifi" && a.addresses.contains(&ip.to_string()));
        sockets.push((wired, UdpSocket::from(s)));
    }
    sockets.sort_by_key(|(wired, _)| !*wired);
    let q = query();
    if sockets.is_empty() {
        return None;
    }
    let mut wifi = None;
    let deadline = Instant::now() + Duration::from_secs(WAIT_SECS);
    while Instant::now() < deadline && !cancel.load(std::sync::atomic::Ordering::Acquire) {
        for (_, s) in &sockets {
            let _ = s.send_to(&q, "224.0.0.251:5353");
        }
        let now = Instant::now();
        let mut buf = [0u8; 9001];
        while now.elapsed() < Duration::from_millis(1000) && Instant::now() < deadline {
            if cancel.load(std::sync::atomic::Ordering::Acquire) {
                return None;
            }
            for (wired, s) in &sockets {
                if let Ok((len, SocketAddr::V4(src))) = s.recv_from(&mut buf) {
                    let ip = *src.ip();
                    if src.port() == 5353 && matches(&buf[..len], fp, ip) == Some(true) {
                        if *wired {
                            return Some(ip);
                        }
                        wifi = Some(ip)
                    }
                }
            }
            std::thread::sleep(Duration::from_millis(15))
        }
        if wifi.is_some() {
            break;
        }
    }
    wifi
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn requires_matching_service_pin_and_port() {
        let fp = "b".repeat(64);
        let ip = Ipv4Addr::new(169, 254, 1, 2);
        assert!(super::super::relevant_query(&query(), &fp));
        let make = |p, t| super::super::announcement(&fp, &[ip], p, t).unwrap();
        let d = make(53001, 120);
        assert_eq!(matches(&d, &fp, ip), Some(true));
        for end in 0..d.len() {
            assert_ne!(matches(&d[..end], &fp, ip), Some(true))
        }
        for bad in [make(53001, 0), make(53002, 120)] {
            assert_ne!(matches(&bad, &fp, ip), Some(true))
        }
        assert_ne!(matches(&d, &"a".repeat(64), ip), Some(true));
        assert_ne!(matches(&d, &fp, Ipv4Addr::LOCALHOST), Some(true));
    }
}
