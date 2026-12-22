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
    let _cleanup = Cleanup(host.dir.clone());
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
    let keys = [
        (16, true),
        (16, false),
        (20, true),
        (20, false),
        (20, true),
        (20, false),
        (37, true),
        (37, false),
        (16, true),
        (68, true),
        (68, false),
        (16, false),
    ];
    if let Some(listener) = socket {
        let trust = TrustStore::open(&host.dir).unwrap();
        trust.add_with_expected_sha256(&pem, &fp).unwrap();
        limits.clipboard = Some(Arc::new(Echo::default()));
        let monitors = default_monitors();
        let backend = Arc::new(RecorderBackend::new(monitors.clone()));
        let server = AgentServer {
            identity: host.identity,
            trust: Arc::new(trust),
            backend: backend.clone(),
            monitors,
            limits,
            video: None,
        };
        let (stop, rx) = tokio::sync::watch::channel(false);
        let task = tokio::spawn(server.run_at(listener, rx));
        // Let the coordinator release the client only after peer trust and
        // the listener are installed. SSH scheduling is outside the handshake.
        println!("SERVER READY");
        io::stdout().flush().unwrap();
        let mut done = String::new();
        tokio::task::spawn_blocking(move || io::stdin().read_line(&mut done))
            .await
            .unwrap()
            .unwrap();
        stop.send(true).unwrap();
        task.await.unwrap().unwrap();
        let events = backend.events();
        let mut expected = vec![
            format!("move monitor={ID1} x=640 y=360"),
            "button left down".into(),
            "button left up".into(),
            "scroll vertical delta=120".into(),
        ];
        for (vk, down) in keys {
            expected.push(format!("key vk={vk} {}", if down { "down" } else { "up" }));
        }
        assert!(
            events
                .windows(expected.len())
                .any(|slice| slice == expected),
            "{events:?}"
        );
        assert!(events.last().is_some_and(|s| s.contains("release_all")));
        println!("INPUT OK");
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
        assert_eq!(session.monitors().len(), 2);
        for event in [
            serde_json::json!({"kind":"move","monitor":ID1,"x":640,"y":360}),
            serde_json::json!({"kind":"button","button":"left","down":true}),
            serde_json::json!({"kind":"button","button":"left","down":false}),
            serde_json::json!({"kind":"scroll","horizontal":false,"delta":120}),
        ] {
            send_json(&session, event).unwrap();
        }
        for (vk, down) in keys {
            send_json(
                &session,
                serde_json::json!({"kind":"key","vk":vk,"down":down}),
            )
            .unwrap();
        }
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
}

struct Cleanup(std::path::PathBuf);
impl Drop for Cleanup {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}
