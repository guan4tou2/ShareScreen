//! DNS-SD advertisement for the explicitly started Agent. TXT is a hint, never trust.
use std::net::Ipv4Addr;
const SERVICE: &str = "_sharescreen._tcp.local";
fn name(out: &mut Vec<u8>, s: &str) {
    for label in s.split('.') {
        out.push(label.len() as u8);
        out.extend_from_slice(label.as_bytes());
    }
    out.push(0);
}
fn rr(out: &mut Vec<u8>, owner: &str, kind: u16, ttl: u32, data: &[u8], unique: bool) {
    name(out, owner);
    out.extend_from_slice(&kind.to_be_bytes());
    out.extend_from_slice(&(if unique { 0x8001u16 } else { 1u16 }).to_be_bytes());
    out.extend_from_slice(&ttl.to_be_bytes());
    out.extend_from_slice(&(data.len() as u16).to_be_bytes());
    out.extend_from_slice(data);
}
pub fn announcement(
    fingerprint: &str,
    addresses: &[Ipv4Addr],
    port: u16,
    ttl: u32,
) -> Option<Vec<u8>> {
    if fingerprint.len() != 64
        || !fingerprint.bytes().all(|c| c.is_ascii_hexdigit())
        || addresses.is_empty()
        || addresses.len() > 8
        || port == 0
    {
        return None;
    }
    let instance = format!("ShareScreen-{}.{}", &fingerprint[..12], SERVICE);
    let host = format!("ss-{}.local", &fingerprint[..12]);
    let mut out = vec![0, 0, 0x84, 0, 0, 0, 0, 0, 0, 0, 0, 0];
    out[7] = (3 + addresses.len()) as u8;
    let mut ptr = Vec::new();
    name(&mut ptr, &instance);
    rr(&mut out, SERVICE, 12, ttl, &ptr, false);
    let mut srv = vec![0, 0, 0, 0];
    srv.extend_from_slice(&port.to_be_bytes());
    name(&mut srv, &host);
    rr(&mut out, &instance, 33, ttl, &srv, true);
    let txt = format!("fp={fingerprint}");
    let mut data = vec![txt.len() as u8];
    data.extend_from_slice(txt.as_bytes());
    data.push(6);
    data.extend_from_slice(b"pv=0.1");
    rr(&mut out, &instance, 16, ttl, &data, true);
    for ip in addresses {
        rr(&mut out, &host, 1, ttl, &ip.octets(), true);
    }
    Some(out)
}
fn dns_name(packet: &[u8], cursor: &mut usize, depth: u8) -> Option<String> {
    if depth > 8 {
        return None;
    }
    let mut parts = Vec::new();
    let mut total = 0;
    loop {
        let n = *packet.get(*cursor)?;
        *cursor += 1;
        if n == 0 {
            break;
        }
        if n & 0xc0 == 0xc0 {
            let second = *packet.get(*cursor)?;
            *cursor += 1;
            let mut other = (((n & 0x3f) as usize) << 8) | second as usize;
            parts.push(dns_name(packet, &mut other, depth + 1)?);
            break;
        }
        if n > 63 {
            return None;
        }
        let bytes = packet.get(*cursor..*cursor + n as usize)?;
        *cursor += n as usize;
        total += n as usize + 1;
        if total > 255 {
            return None;
        }
        parts.push(std::str::from_utf8(bytes).ok()?.to_ascii_lowercase());
    }
    let result = parts.join(".");
    (result.len() <= 255).then_some(result)
}
pub fn relevant_query(packet: &[u8], fingerprint: &str) -> bool {
    if packet.len() < 12 || packet.len() > 9000 || packet[2] & 0x80 != 0 || fingerprint.len() != 64
    {
        return false;
    }
    let count = u16::from_be_bytes([packet[4], packet[5]]) as usize;
    if count > 32 {
        return false;
    }
    let instance = format!("sharescreen-{}.{}", &fingerprint[..12], SERVICE);
    let host = format!("ss-{}.local", &fingerprint[..12]);
    let mut cursor = 12;
    for _ in 0..count {
        let Some(name) = dns_name(packet, &mut cursor, 0) else {
            return false;
        };
        let Some(tail) = packet.get(cursor..cursor + 4) else {
            return false;
        };
        cursor += 4;
        let kind = u16::from_be_bytes([tail[0], tail[1]]);
        let class = u16::from_be_bytes([tail[2], tail[3]]) & 0x7fff;
        if class == 1
            && (name == SERVICE || name == instance || name == host)
            && [1, 12, 16, 33, 255].contains(&kind)
        {
            return true;
        }
    }
    false
}
#[cfg(windows)]
pub async fn advertise(
    fingerprint: String,
    addresses: Vec<Ipv4Addr>,
    mut stop: tokio::sync::watch::Receiver<bool>,
) -> Result<(), String> {
    use socket2::{Domain, Protocol, Socket, Type};
    use std::{
        net::{Ipv4Addr, SocketAddr},
        time::{Duration, Instant},
    };
    let multicast = Ipv4Addr::new(224, 0, 0, 251);
    let destination = SocketAddr::new(multicast.into(), 5353);
    let listener =
        Socket::new(Domain::IPV4, Type::DGRAM, Some(Protocol::UDP)).map_err(|e| e.to_string())?;
    listener
        .set_reuse_address(true)
        .map_err(|e| e.to_string())?;
    listener
        .bind(&SocketAddr::new(Ipv4Addr::UNSPECIFIED.into(), 5353).into())
        .map_err(|e| e.to_string())?;
    let mut senders = Vec::new();
    for ip in &addresses {
        listener
            .join_multicast_v4(&multicast, ip)
            .map_err(|e| e.to_string())?;
        let socket = Socket::new(Domain::IPV4, Type::DGRAM, Some(Protocol::UDP))
            .map_err(|e| e.to_string())?;
        socket.set_reuse_address(true).map_err(|e| e.to_string())?;
        socket
            .bind(&SocketAddr::new((*ip).into(), 5353).into())
            .map_err(|e| e.to_string())?;
        socket.set_multicast_if_v4(ip).map_err(|e| e.to_string())?;
        socket
            .set_multicast_ttl_v4(255)
            .map_err(|e| e.to_string())?;
        socket.set_nonblocking(true).map_err(|e| e.to_string())?;
        senders.push(tokio::net::UdpSocket::from_std(socket.into()).map_err(|e| e.to_string())?);
    }
    listener.set_nonblocking(true).map_err(|e| e.to_string())?;
    let listener = tokio::net::UdpSocket::from_std(listener.into()).map_err(|e| e.to_string())?;
    let packet =
        announcement(&fingerprint, &addresses, 53001, 120).ok_or("invalid discovery inventory")?;
    let goodbye = announcement(&fingerprint, &addresses, 53001, 0).unwrap();
    let mut timer = tokio::time::interval(Duration::from_secs(10));
    let mut buf = [0u8; 9000];
    let mut last = Instant::now() - Duration::from_secs(1);
    loop {
        let mut send = false;
        tokio::select! {
            _=stop.changed()=>{for socket in &senders{let _=socket.send_to(&goodbye,destination).await;}break;}
            _=timer.tick()=>{send=true;}
            received=listener.recv_from(&mut buf)=>{if let Ok((length,_))=received {send=relevant_query(&buf[..length],&fingerprint) && last.elapsed()>Duration::from_millis(250);}}
        }
        if send {
            for socket in &senders {
                socket
                    .send_to(&packet, destination)
                    .await
                    .map_err(|e| e.to_string())?;
            }
            last = Instant::now();
        }
    }
    Ok(())
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn valid_records_and_malformed_queries() {
        let fp = "a".repeat(64);
        let bytes = announcement(&fp, &[Ipv4Addr::new(192, 168, 1, 2)], 53001, 120).unwrap();
        assert_eq!(&bytes[..8], &[0, 0, 0x84, 0, 0, 0, 0, 4]);
        assert!(bytes
            .windows(67)
            .any(|s| s == format!("fp={fp}").as_bytes()));
        let mut query = vec![0; 12];
        query[5] = 1;
        name(&mut query, SERVICE);
        query.extend_from_slice(&[0, 12, 0, 1]);
        assert!(relevant_query(&query, &fp));
        query.truncate(query.len() - 1);
        assert!(!relevant_query(&query, &fp));
        let mut looping = vec![0; 12];
        looping[5] = 1;
        looping.extend_from_slice(&[0xc0, 12, 0, 12, 0, 1]);
        assert!(!relevant_query(&looping, &fp));
        assert!(announcement("bad", &[Ipv4Addr::LOCALHOST], 0, 1).is_none());
    }
}
