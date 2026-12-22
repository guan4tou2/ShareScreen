//! DNS-SD advertisement and lookup through mdns-sd. TXT is a hint, never trust:
//! only the TLS pin authorizes the selected peer.
use mdns_sd::{IfKind, ResolvedService, ServiceDaemon, ServiceInfo};
use std::net::Ipv4Addr;

pub const SERVICE: &str = "_sharescreen._tcp.local.";
pub const PORT: u16 = 53001;

fn valid_fingerprint(fp: &str) -> bool {
    fp.len() == 64 && fp.bytes().all(|c| c.is_ascii_hexdigit())
}

/// The record set this Agent publishes. Names match what earlier releases sent,
/// so older Macs keep listing the device the same way.
pub fn service(fingerprint: &str, addresses: &[Ipv4Addr], port: u16) -> Option<ServiceInfo> {
    if !valid_fingerprint(fingerprint) || addresses.is_empty() || addresses.len() > 8 || port == 0 {
        return None;
    }
    let short = &fingerprint[..12];
    // "os" is an OS hint for the device list before connecting; Hello confirms it after TLS.
    let txt = [("fp", fingerprint), ("pv", "0.1"), ("os", "windows")];
    ServiceInfo::new(
        SERVICE,
        &format!("ShareScreen-{short}"),
        &format!("ss-{short}.local."),
        &addresses
            .iter()
            .map(|ip| std::net::IpAddr::V4(*ip))
            .collect::<Vec<_>>()[..],
        port,
        &txt[..],
    )
    .ok()
}

/// Addresses of a resolved peer that may carry the session for `fp`: the TXT
/// fingerprint must match, the port must be the control port, and only private or
/// link-local IPv4 is used. A Mac pins its advertisement to one address with `ip=`.
pub fn candidates(found: &ResolvedService, fp: &str) -> Vec<Ipv4Addr> {
    let fingerprint = found.get_property_val_str("fp").unwrap_or_default();
    if !valid_fingerprint(fp) || !fingerprint.eq_ignore_ascii_case(fp) || found.port != PORT {
        return Vec::new();
    }
    let bound = found.get_property_val_str("ip").map(str::parse::<Ipv4Addr>);
    let mut out: Vec<_> = found
        .get_addresses_v4()
        .into_iter()
        .filter(|ip| ip.is_private() || ip.is_link_local())
        .filter(|ip| match &bound {
            Some(Ok(only)) => only == ip,
            Some(Err(_)) => false,
            None => true,
        })
        .collect();
    out.sort();
    out
}

/// A daemon that only uses the given local addresses' interfaces.
fn daemon(local: &[Ipv4Addr]) -> Result<ServiceDaemon, String> {
    let daemon = ServiceDaemon::new().map_err(|e| e.to_string())?;
    daemon
        .disable_interface(IfKind::All)
        .map_err(|e| e.to_string())?;
    for ip in local {
        daemon
            .enable_interface(IfKind::Addr((*ip).into()))
            .map_err(|e| e.to_string())?;
    }
    Ok(daemon)
}

/// Publishes until `stop` changes, then sends goodbye records.
pub async fn advertise(
    fingerprint: String,
    addresses: Vec<Ipv4Addr>,
    mut stop: tokio::sync::watch::Receiver<bool>,
) -> Result<(), String> {
    let info = service(&fingerprint, &addresses, PORT).ok_or("invalid discovery inventory")?;
    let fullname = info.get_fullname().to_owned();
    let daemon = daemon(&addresses)?;
    daemon.register(info).map_err(|e| e.to_string())?;
    let _ = stop.changed().await;
    if let Ok(done) = daemon.unregister(&fullname) {
        let _ = done.recv_timeout(std::time::Duration::from_secs(1));
    }
    let _ = daemon.shutdown();
    Ok(())
}

pub mod browse {
    use super::*;
    use mdns_sd::ServiceEvent;
    use std::{
        sync::atomic::{AtomicBool, Ordering},
        time::{Duration, Instant},
    };

    pub const WAIT_SECS: u64 = 15;

    /// Looks for `fp` on the given local addresses. A wired answer wins at once; a
    /// Wi-Fi answer is kept until the current round ends in case a wired one follows.
    pub fn find_on(
        fp: &str,
        local: &[Ipv4Addr],
        wired: impl Fn(Ipv4Addr) -> bool,
        cancel: &AtomicBool,
        wait: Duration,
    ) -> Option<Ipv4Addr> {
        if local.is_empty() || !valid_fingerprint(fp) {
            return None;
        }
        let daemon = daemon(local).ok()?;
        let events = daemon.browse(SERVICE).ok()?;
        let deadline = Instant::now() + wait;
        let mut wifi: Option<(Ipv4Addr, Instant)> = None;
        let found = loop {
            if cancel.load(Ordering::Acquire) {
                break None;
            }
            let now = Instant::now();
            if now >= deadline {
                break wifi.map(|(ip, _)| ip);
            }
            if let Some((ip, since)) = wifi {
                if now.duration_since(since) > Duration::from_secs(1) {
                    break Some(ip);
                }
            }
            let Ok(event) = events.recv_timeout(Duration::from_millis(100)) else {
                continue;
            };
            if let ServiceEvent::ServiceResolved(service) = event {
                let addresses = candidates(&service, fp);
                if let Some(ip) = addresses.iter().copied().find(|ip| wired(*ip)) {
                    break Some(ip);
                }
                if wifi.is_none() {
                    wifi = addresses.first().map(|ip| (*ip, now));
                }
            }
        };
        let _ = daemon.stop_browse(SERVICE);
        let _ = daemon.shutdown();
        found
    }

    #[cfg(windows)]
    pub fn find(fp: &str, cancel: &AtomicBool) -> Option<Ipv4Addr> {
        use std::net::IpAddr;
        let report = crate::network::inventory(&[]);
        let local: Vec<Ipv4Addr> = crate::network::automatic_addresses(&report, 0)
            .into_iter()
            .filter_map(|a| match a.ip() {
                IpAddr::V4(ip) => Some(ip),
                IpAddr::V6(_) => None,
            })
            .collect();
        // A peer is "wired" when it shares a /24 with a non-Wi-Fi adapter, or is
        // link-local (USB4 and Thunderbolt direct links).
        let wired_local: Vec<Ipv4Addr> = report
            .adapters
            .iter()
            .filter(|a| a.kind != "wifi")
            .flat_map(|a| a.addresses.iter().filter_map(|s| s.parse().ok()))
            .collect();
        let wired = |peer: Ipv4Addr| {
            peer.is_link_local()
                || wired_local
                    .iter()
                    .any(|l: &Ipv4Addr| l.octets()[..3] == peer.octets()[..3])
        };
        find_on(fp, &local, wired, cancel, Duration::from_secs(WAIT_SECS))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn publishes_the_same_names_and_hints_as_before() {
        let fp = "a".repeat(64);
        let info = service(&fp, &[Ipv4Addr::new(192, 168, 1, 2)], PORT).unwrap();
        assert_eq!(
            info.get_fullname(),
            "ShareScreen-aaaaaaaaaaaa._sharescreen._tcp.local."
        );
        assert_eq!(info.get_hostname(), "ss-aaaaaaaaaaaa.local.");
        assert_eq!(info.get_property_val_str("fp"), Some(fp.as_str()));
        assert_eq!(info.get_property_val_str("os"), Some("windows"));
        assert_eq!(info.get_property_val_str("pv"), Some("0.1"));
        assert!(service("bad", &[Ipv4Addr::LOCALHOST], PORT).is_none());
        assert!(service(&fp, &[], PORT).is_none());
        assert!(service(&fp, &[Ipv4Addr::new(10, 0, 0, 1); 9], PORT).is_none());
        assert!(service(&fp, &[Ipv4Addr::new(10, 0, 0, 1)], 0).is_none());
    }

    fn resolved(txt: &[(&str, &str)], ips: &[Ipv4Addr], port: u16) -> ResolvedService {
        let info = ServiceInfo::new(
            SERVICE,
            "peer",
            "peer.local.",
            &ips.iter()
                .map(|ip| std::net::IpAddr::V4(*ip))
                .collect::<Vec<_>>()[..],
            port,
            txt,
        )
        .unwrap();
        info.as_resolved_service()
    }

    #[test]
    fn accepts_only_the_pinned_peer_on_local_addresses() {
        let fp = "B".repeat(64);
        let lan = Ipv4Addr::new(192, 168, 1, 9);
        let link = Ipv4Addr::new(169, 254, 3, 4);
        let public = Ipv4Addr::new(8, 8, 8, 8);
        let lower = fp.to_lowercase();
        let found = resolved(&[("fp", &lower)], &[lan, link, public], PORT);
        assert_eq!(candidates(&found, &fp), vec![link, lan]);
        assert!(candidates(&resolved(&[("fp", &"c".repeat(64))], &[lan], PORT), &fp).is_empty());
        assert!(candidates(&resolved(&[("fp", &fp)], &[lan], 53002), &fp).is_empty());
        assert!(candidates(&resolved(&[], &[lan], PORT), &fp).is_empty());
        // A Mac names the one address that serves this session.
        let pinned = resolved(&[("fp", &fp), ("ip", "169.254.3.4")], &[lan, link], PORT);
        assert_eq!(candidates(&pinned, &fp), vec![link]);
        let broken = resolved(&[("fp", &fp), ("ip", "nope")], &[lan], PORT);
        assert!(candidates(&broken, &fp).is_empty());
    }

    #[test]
    fn lookup_stops_when_cancelled_or_given_nothing() {
        use std::sync::atomic::AtomicBool;
        let fp = "d".repeat(64);
        let never = |_| false;
        let wait = std::time::Duration::from_secs(5);
        assert_eq!(
            browse::find_on(&fp, &[], never, &AtomicBool::new(false), wait),
            None
        );
        assert_eq!(
            browse::find_on(
                "bad",
                &[Ipv4Addr::LOCALHOST],
                never,
                &AtomicBool::new(false),
                wait
            ),
            None
        );
        let start = std::time::Instant::now();
        assert_eq!(
            browse::find_on(
                &fp,
                &[Ipv4Addr::LOCALHOST],
                never,
                &AtomicBool::new(true),
                wait
            ),
            None
        );
        assert!(start.elapsed() < wait);
    }
}

/// Real-network check against the OS's own mDNS stack. Run by hand:
/// `SS_MDNS_IP=<local IPv4> cargo test -p sharescreen-windows --lib -- --ignored mdns_interop`
#[cfg(test)]
mod interop {
    use super::*;
    use std::{process::Command, sync::atomic::AtomicBool, time::Duration};

    fn local() -> Option<Ipv4Addr> {
        std::env::var("SS_MDNS_IP").ok()?.parse().ok()
    }

    #[test]
    #[ignore]
    fn mdns_interop_published_record_is_seen_by_the_system_browser() {
        let Some(ip) = local() else { return };
        let fp = "e".repeat(64);
        let rt = tokio::runtime::Runtime::new().unwrap();
        let (stop, rx) = tokio::sync::watch::channel(false);
        let task = rt.spawn(advertise(fp.clone(), vec![ip], rx));
        let out = Command::new("sh")
            .args(["-c", "dns-sd -L ShareScreen-eeeeeeeeeeee _sharescreen._tcp local. & p=$!; sleep 4; kill $p"])
            .output()
            .unwrap();
        stop.send(true).unwrap();
        rt.block_on(task).unwrap().unwrap();
        let text = String::from_utf8_lossy(&out.stdout);
        assert!(text.contains("ss-eeeeeeeeeeee.local.:53001"), "{text}");
        assert!(
            text.contains(&format!("fp={fp}")) && text.contains("os=windows"),
            "{text}"
        );
    }

    #[test]
    #[ignore]
    fn mdns_interop_finds_a_system_advertised_peer() {
        let Some(ip) = local() else { return };
        let fp = "f".repeat(64);
        let mut child = Command::new("dns-sd")
            .args([
                "-R",
                "ShareScreen-interop",
                "_sharescreen._tcp",
                "local.",
                "53001",
                &format!("fp={fp}"),
                "os=macos",
            ])
            .spawn()
            .unwrap();
        std::thread::sleep(Duration::from_millis(500));
        let found = browse::find_on(
            &fp,
            &[ip],
            |_| true,
            &AtomicBool::new(false),
            Duration::from_secs(8),
        );
        let _ = child.kill();
        let _ = child.wait();
        let found = found.expect("system-advertised peer not found");
        assert!(found.is_private() || found.is_link_local(), "{found}");
    }

    /// Two-machine check: publish `SS_MDNS_FP` on `SS_MDNS_IP` for `SS_MDNS_SECS` seconds.
    #[test]
    #[ignore]
    fn mdns_remote_advertise() {
        let (Some(ip), Ok(fp)) = (local(), std::env::var("SS_MDNS_FP")) else {
            return;
        };
        let secs = std::env::var("SS_MDNS_SECS")
            .ok()
            .and_then(|s| s.parse().ok())
            .unwrap_or(10);
        let rt = tokio::runtime::Runtime::new().unwrap();
        let (stop, rx) = tokio::sync::watch::channel(false);
        let task = rt.spawn(advertise(fp, vec![ip], rx));
        std::thread::sleep(Duration::from_secs(secs));
        stop.send(true).unwrap();
        rt.block_on(task).unwrap().unwrap();
    }

    /// Two-machine check on Windows: the production lookup finds `SS_MDNS_FP`.
    #[cfg(windows)]
    #[test]
    #[ignore]
    fn mdns_remote_find() {
        let Ok(fp) = std::env::var("SS_MDNS_FP") else {
            return;
        };
        let found = browse::find(&fp, &AtomicBool::new(false));
        println!("FOUND {found:?}");
        assert!(found.is_some());
    }
}
