//! An authenticated read-only probe. Never creates an input session or replaces the active one.
use crate::{
    client::peer_fingerprint_hex,
    framing::{self, Accum},
    session::SessionInner,
};
use sharescreen_protocol::{ControlMsg, Envelope, PROTOCOL_CURRENT};
use std::{net::SocketAddr, sync::Arc, time::Duration};

pub async fn probe(
    inner: Arc<SessionInner>,
    address: SocketAddr,
) -> Result<serde_json::Value, String> {
    let snapshot = inner.diagnostics.snapshot();
    let listed = snapshot["remote"]["listeners"].as_array().is_some_and(|a| {
        a.iter()
            .any(|s| s.as_str() == Some(address.to_string().as_str()))
    });
    if !snapshot["supported"].as_bool().unwrap_or(false)
        || !listed
        || snapshot["report_age_ms"]
            .as_u64()
            .is_none_or(|age| age > 60_000)
    {
        return Err("probe address not recently advertised by paired peer".into());
    }
    let expected = inner
        .peer_fingerprint
        .read()
        .unwrap()
        .clone()
        .ok_or("paired peer missing")?;
    let config = inner
        .video
        .link
        .lock()
        .unwrap()
        .as_ref()
        .map(|l| l.config.clone())
        .ok_or("TLS configuration unavailable")?;
    probe_config(config, address, expected).await
}

pub async fn discovery_probe(
    identity: crate::identity::Identity,
    pins: std::collections::HashSet<[u8; 32]>,
    address: SocketAddr,
    expected: String,
) -> Result<serde_json::Value, String> {
    let wanted = crate::trust::hex_to_32(&expected).ok_or("invalid peer fingerprint")?;
    if !pins.contains(&wanted) {
        return Err("discovered peer has not been paired".into());
    }
    if !address.ip().is_loopback()
        && !matches!(address.ip(),std::net::IpAddr::V4(ip) if ip.is_private() || ip.is_link_local())
    {
        return Err("discovery only probes local IPv4 networks".into());
    }
    let config = crate::tls_config::client_config([wanted].into_iter().collect(), &identity)
        .map_err(|e| e.to_string())?;
    probe_config(Arc::new(config), address, expected).await
}

/// How long wired candidates lead before the others start (Happy Eyeballs, as in RFC 8305).
pub const WIRED_HEAD_START: Duration = Duration::from_millis(100);
/// The most candidates probed in one race.
pub const RACE_LIMIT: usize = 8;

/// Probes the paired computer's candidate addresses at once and returns the first that proves to
/// be that computer. Wired candidates start first and the rest `WIRED_HEAD_START` later; when one
/// answers, the other probes are cancelled. Each probe pins the same leaf fingerprint, so only the
/// paired computer can win. Never opens an input session.
pub async fn race(
    identity: crate::identity::Identity,
    pins: std::collections::HashSet<[u8; 32]>,
    candidates: Vec<(SocketAddr, bool)>,
    expected: String,
) -> Result<serde_json::Value, String> {
    let wanted = crate::trust::hex_to_32(&expected).ok_or("invalid peer fingerprint")?;
    if !pins.contains(&wanted) {
        return Err("peer has not been paired".into());
    }
    let config = crate::tls_config::client_config([wanted].into_iter().collect(), &identity)
        .map_err(|e| e.to_string())?;
    race_config(Arc::new(config), candidates, expected, WIRED_HEAD_START).await
}

/// `race` with a ready TLS configuration and head start.
pub async fn race_config(
    config: Arc<rustls::ClientConfig>,
    candidates: Vec<(SocketAddr, bool)>,
    expected: String,
    head_start: Duration,
) -> Result<serde_json::Value, String> {
    let mut seen = std::collections::HashSet::new();
    let candidates: Vec<_> = candidates
        .into_iter()
        .filter(|(address, _)| {
            let ip = address.ip();
            !ip.is_unspecified()
                && !ip.is_multicast()
                && ip != std::net::IpAddr::V4(std::net::Ipv4Addr::BROADCAST)
                && seen.insert(*address)
        })
        .take(RACE_LIMIT)
        .collect();
    if candidates.is_empty() {
        return Err("no usable candidate".into());
    }
    let lead = candidates.iter().any(|(_, wired)| *wired);
    // Dropping the set aborts the probes still running.
    let mut probes = tokio::task::JoinSet::new();
    for (address, wired) in candidates {
        let (config, expected) = (config.clone(), expected.clone());
        let wait = if lead && !wired {
            head_start
        } else {
            Duration::ZERO
        };
        probes.spawn(async move {
            tokio::time::sleep(wait).await;
            probe_config(config, address, expected).await
        });
    }
    let mut last = String::from("no candidate answered");
    while let Some(done) = probes.join_next().await {
        match done {
            Ok(Ok(reply)) => return Ok(reply),
            Ok(Err(error)) => last = error,
            Err(_) => {}
        }
    }
    Err(last)
}

async fn probe_config(
    config: Arc<rustls::ClientConfig>,
    address: SocketAddr,
    expected: String,
) -> Result<serde_json::Value, String> {
    tokio::time::timeout(Duration::from_secs(3), async {
        let tcp=tokio::net::TcpStream::connect(address).await.map_err(|_|"probe unreachable")?;
        tcp.set_nodelay(true).map_err(|_|"probe socket unavailable")?;
        let local=tcp.local_addr().map_err(|_|"probe endpoint unavailable")?;
        let name=rustls_pki_types::ServerName::try_from(format!("{}.ip.sharescreen",address.ip())).map_err(|_|"invalid address")?;
        let mut tls=tokio_rustls::TlsConnector::from(config).connect(name,tcp).await.map_err(|_|"probe identity rejected")?;
        if peer_fingerprint_hex(&tls).map_err(|_|"probe certificate missing")?!=expected {return Err("probe peer differs from paired computer");}
        let mut random=[0u8;8];getrandom::fill(&mut random).map_err(|_|"random unavailable")?;
        let nonce=u64::from_le_bytes(random).max(1);
        let bytes=sharescreen_protocol::encode(&Envelope{protocol:PROTOCOL_CURRENT,session_id:nonce,generation:nonce,seq:1,payload:ControlMsg::LinkProbe}).map_err(|_|"probe encode failed")?;
        let started=std::time::Instant::now();
        framing::write_all_with_timeout(&mut tls,&bytes,Duration::from_secs(2)).await.map_err(|_|"probe write failed")?;
        let body=Accum::default().next_frame(&mut tls,Duration::from_secs(2),Duration::from_secs(2)).await.map_err(|_|"probe read failed")?.ok_or("probe closed")?;
        let reply=sharescreen_protocol::decode(&body).map_err(|_|"invalid probe reply")?;
        let network=match &reply.payload {ControlMsg::LinkProbeAck{network,..}=>network.clone(),_=>None};
        if network.as_ref().is_some_and(|n|!n.valid()){return Err("invalid probe inventory");}
        if reply.session_id!=nonce || reply.generation!=nonce || reply.seq!=1 || !matches!(reply.payload,ControlMsg::LinkProbeAck{ref public_id,..} if public_id==&expected) {return Err("probe reply mismatch");}
        Ok(serde_json::json!({"ok":true,"state":"ready","address":address.to_string(),"peer_fingerprint":expected,"local_endpoint":local.to_string(),"network":network,"rtt_ms":started.elapsed().as_secs_f64()*1000.0}))
    }).await.map_err(|_|"probe timeout".to_string())?.map_err(str::to_string)
}
