//! Opt-in two-host acceptance. Exchange only ephemeral public certificates via
//! an already authenticated operator channel. No OS clipboard or input access.
mod common;
use common::*;
use sharescreen_session::{
    certs,
    clipboard::{set_enabled, ClipboardBackend},
    server::AgentServer,
    trust::TrustStore,
};
use std::{
    io::{self, Write},
    net::SocketAddr,
    sync::{Arc, Mutex},
    time::Duration,
};

#[derive(Default)]
struct Echo(Mutex<Option<String>>);
impl ClipboardBackend for Echo {
    fn reset(&self, _: bool) {
        self.0.lock().unwrap().take();
    }
    fn take_local(&self) -> Option<String> {
        self.0.lock().unwrap().take()
    }
    fn set_remote(&self, text: &str) {
        assert_eq!(text, "ShareScreen test");
        *self.0.lock().unwrap() = Some("ShareScreen reply".into());
    }
}

#[tokio::test]
#[ignore = "requires a second host and authenticated test harness"]
async fn paired_hosts() {
    let host = setup_identity("paired-host");
    let addr: SocketAddr = std::env::var("SS_TEST_ADDR").unwrap().parse().unwrap();
    assert!(matches!(addr.ip(),std::net::IpAddr::V4(ip) if ip.is_link_local() || ip.is_loopback()));
    let listen = addr.port() == 0;
    let socket = if listen {
        Some(tokio::net::TcpListener::bind(addr).await.unwrap())
    } else {
        None
    };
    let endpoint = socket
        .as_ref()
        .map(|s| s.local_addr().unwrap())
        .unwrap_or(addr);
    println!(
        "PUBLIC {} {}",
        endpoint,
        serde_json::to_string(&host.pem).unwrap()
    );
    io::stdout().flush().unwrap();
    let mut line = String::new();
    io::stdin().read_line(&mut line).unwrap();
    let pem: String = serde_json::from_str(line.trim()).unwrap();
    let fp = certs::sha256_hex(&certs::parse_certificate_pem(&pem).unwrap());
    let mut limits = default_limits();
    limits.clipboard_only = true;
    if let Some(listener) = socket {
        let trust = TrustStore::open(&host.dir).unwrap();
        trust.add_with_expected_sha256(&pem, &fp).unwrap();
        limits.clipboard = Some(Arc::new(Echo::default()));
        let server = AgentServer {
            identity: host.identity,
            trust: Arc::new(trust),
            backend: Arc::new(RecorderBackend::default()),
            monitors: vec![],
            limits,
            video: None,
        };
        let (stop, rx) = tokio::sync::watch::channel(false);
        let task = tokio::spawn(server.run_at(listener, rx));
        let mut done = String::new();
        tokio::task::spawn_blocking(move || io::stdin().read_line(&mut done))
            .await
            .unwrap()
            .unwrap();
        stop.send(true).unwrap();
        task.await.unwrap().unwrap();
    } else {
        let session = connect_client(&host, &fp, &addr.to_string(), limits).unwrap();
        let state = wait_state(&session, "connected", Duration::from_secs(7))
            .await
            .unwrap();
        let info: serde_json::Value = serde_json::from_str(&state).unwrap();
        assert_eq!(info["state"], "connected", "{}", info["error"]);
        println!(
            "ENDPOINTS {} {} ROLES {}",
            info["network"]["local_endpoint"], info["network"]["peer_endpoint"], info["roles"]
        );
        assert!(session.monitors().is_empty());
        assert!(set_enabled(&session, true));
        assert!(session.clipboard.offer("ShareScreen test"));
        tokio::time::timeout(Duration::from_secs(6), async {
            loop {
                if let Some(reply) = session.clipboard.take_received() {
                    assert_eq!(reply, "ShareScreen reply");
                    break;
                }
                tokio::time::sleep(Duration::from_millis(25)).await;
            }
        })
        .await
        .unwrap();
        session.teardown(Phase::Disconnected { reason: None });
        println!("ROUNDTRIP OK");
    }
    std::fs::remove_dir_all(host.dir).unwrap();
}
