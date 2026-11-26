mod common;
use common::setup_identity;
use sharescreen_session::{
    pairing::{pair_client, OfferSnapshot, PairingPolicy, PairingServer},
    trust::TrustStore,
};
use std::{sync::Arc, time::Duration};

fn offer(
    identity: sharescreen_session::identity::Identity,
    trust: TrustStore,
    policy: PairingPolicy,
) -> PairingServer {
    PairingServer::start(
        identity,
        trust,
        vec!["127.0.0.1:0".parse().unwrap()],
        policy,
    )
    .unwrap()
}
async fn wait(server: &PairingServer, phase: &str) -> OfferSnapshot {
    tokio::time::timeout(Duration::from_secs(3), async {
        loop {
            let s = server.snapshot();
            if s.phase == phase {
                return s;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    })
    .await
    .unwrap()
}
#[tokio::test]
async fn both_sides_commit_only_after_exact_local_approval_and_offer_is_one_use() {
    let mac = setup_identity("pair-mac");
    let win = setup_identity("pair-win");
    let mt = TrustStore::open(&mac.dir).unwrap();
    let wt = TrustStore::open(&win.dir).unwrap();
    let server = offer(win.identity.clone(), wt.clone(), PairingPolicy::default());
    let snapshot = server.snapshot();
    let code = snapshot.code;
    let address = snapshot.listeners[0];
    let mt_client = mt.clone();
    let mac_identity = mac.identity.clone();
    let client = tokio::spawn(async move {
        pair_client(&mac_identity, &mt_client, address, &code, "Test Mac", || {}).await
    });
    let pending = wait(&server, "pending").await;
    assert!(mt.list().unwrap().is_empty());
    assert!(wt.list().unwrap().is_empty());
    assert!(server.decide("old-unseen-request", true).is_err());
    server.decide(&pending.request_id, true).unwrap();
    assert_eq!(client.await.unwrap().unwrap(), win.fp_hex);
    let complete = wait(&server, "complete").await;
    assert!(complete.code.is_empty());
    assert!(complete.request_id.is_empty());
    assert_eq!(mt.list().unwrap(), vec![win.fp_hex.clone()]);
    assert_eq!(wt.list().unwrap(), vec![mac.fp_hex.clone()]);
    assert!(server.decide(&pending.request_id, true).is_err());
    assert!(tokio::net::TcpStream::connect(address).await.is_err());
    // New pins must work with the unchanged ordinary control protocol.
    let backend = Arc::new(common::RecorderBackend::default());
    let (control, stop, task) = common::start_server(
        common::reload(&win),
        vec![common::monitor(
            common::ID1,
            "Windows",
            0,
            0,
            1920,
            1080,
            100,
        )],
        backend.clone(),
        Default::default(),
    )
    .await;
    let session = common::connect_client(&mac, &win.fp_hex, &control, Default::default()).unwrap();
    let status = common::wait_state(&session, "connected", Duration::from_secs(3))
        .await
        .unwrap();
    assert_eq!(
        serde_json::from_str::<serde_json::Value>(&status).unwrap()["state"],
        "connected"
    );
    assert!(backend.events().iter().all(|e| e == "release_all"));
    let _ = stop.send(true);
    let _ = task.await;
}
#[tokio::test]
async fn wrong_codes_exhaust_global_attempt_limit_without_trust() {
    let mac = setup_identity("pair-wrong-mac");
    let win = setup_identity("pair-wrong-win");
    let mt = TrustStore::open(&mac.dir).unwrap();
    let wt = TrustStore::open(&win.dir).unwrap();
    let server = offer(
        win.identity,
        wt.clone(),
        PairingPolicy {
            max_attempts: 2,
            ..Default::default()
        },
    );
    let snapshot = server.snapshot();
    let wrong = if snapshot.code == "000000" {
        "000001"
    } else {
        "000000"
    };
    for _ in 0..2 {
        assert!(pair_client(
            &mac.identity,
            &mt,
            snapshot.listeners[0],
            wrong,
            "Mac",
            || panic!("wrong code reached approval")
        )
        .await
        .is_err());
    }
    let closed = wait(&server, "closed").await;
    assert_eq!(closed.attempts_left, 0);
    assert!(closed.code.is_empty());
    assert!(mt.list().unwrap().is_empty());
    assert!(wt.list().unwrap().is_empty());
}
#[tokio::test]
async fn explicit_rejection_never_persists_a_certificate() {
    let mac = setup_identity("pair-reject-mac");
    let win = setup_identity("pair-reject-win");
    let mt = TrustStore::open(&mac.dir).unwrap();
    let wt = TrustStore::open(&win.dir).unwrap();
    let server = offer(win.identity, wt.clone(), PairingPolicy::default());
    let snapshot = server.snapshot();
    let mt_client = mt.clone();
    let client = tokio::spawn(async move {
        pair_client(
            &mac.identity,
            &mt_client,
            snapshot.listeners[0],
            &snapshot.code,
            "Mac",
            || {},
        )
        .await
    });
    let pending = wait(&server, "pending").await;
    server.decide(&pending.request_id, false).unwrap();
    assert!(client.await.unwrap().is_err());
    wait(&server, "closed").await;
    assert!(mt.list().unwrap().is_empty());
    assert!(wt.list().unwrap().is_empty());
}
#[tokio::test]
async fn offer_expiry_and_cancel_close_listeners_and_clear_codes() {
    let win = setup_identity("pair-expire");
    let wt = TrustStore::open(&win.dir).unwrap();
    let server = offer(
        win.identity.clone(),
        wt.clone(),
        PairingPolicy {
            lifetime: Duration::from_millis(80),
            ..Default::default()
        },
    );
    let address = server.snapshot().listeners[0];
    assert!(wait(&server, "closed").await.code.is_empty());
    assert!(tokio::net::TcpStream::connect(address).await.is_err());
    let second = offer(win.identity, wt.clone(), PairingPolicy::default());
    let address = second.snapshot().listeners[0];
    second.cancel();
    assert!(wait(&second, "closed").await.code.is_empty());
    assert!(tokio::net::TcpStream::connect(address).await.is_err());
    assert!(wt.list().unwrap().is_empty());
}
#[tokio::test]
async fn cancelling_pending_offer_rejects_late_approval() {
    let mac = setup_identity("pair-cancel-mac");
    let win = setup_identity("pair-cancel-win");
    let mt = TrustStore::open(&mac.dir).unwrap();
    let wt = TrustStore::open(&win.dir).unwrap();
    let server = Arc::new(offer(win.identity, wt.clone(), PairingPolicy::default()));
    let snapshot = server.snapshot();
    let mt_client = mt.clone();
    let client = tokio::spawn(async move {
        pair_client(
            &mac.identity,
            &mt_client,
            snapshot.listeners[0],
            &snapshot.code,
            "Mac",
            || {},
        )
        .await
    });
    let pending = wait(&server, "pending").await;
    server.cancel();
    assert!(server.decide(&pending.request_id, true).is_err());
    assert!(client.await.unwrap().is_err());
    wait(&server, "closed").await;
    assert!(mt.list().unwrap().is_empty());
    assert!(wt.list().unwrap().is_empty());
}
#[tokio::test]
async fn disconnected_mac_cannot_be_approved_into_trust() {
    let mac = setup_identity("pair-disconnect-mac");
    let win = setup_identity("pair-disconnect-win");
    let mt = TrustStore::open(&mac.dir).unwrap();
    let wt = TrustStore::open(&win.dir).unwrap();
    let server = offer(win.identity, wt.clone(), PairingPolicy::default());
    let snapshot = server.snapshot();
    let mt_client = mt.clone();
    let client = tokio::spawn(async move {
        pair_client(
            &mac.identity,
            &mt_client,
            snapshot.listeners[0],
            &snapshot.code,
            "Mac",
            || {},
        )
        .await
    });
    let pending = wait(&server, "pending").await;
    client.abort();
    let _ = client.await;
    wait(&server, "closed").await;
    assert!(server.decide(&pending.request_id, true).is_err());
    assert!(mt.list().unwrap().is_empty());
    assert!(wt.list().unwrap().is_empty());
}
#[tokio::test]
async fn correct_code_does_not_bypass_certificate_private_key_proof() {
    let mac = setup_identity("pair-key-mac");
    let win = setup_identity("pair-key-win");
    let mt = TrustStore::open(&mac.dir).unwrap();
    let wt = TrustStore::open(&win.dir).unwrap();
    let mut invalid = win.identity;
    invalid.certificate_der = mac.identity.certificate_der.clone();
    let server = offer(
        invalid,
        wt.clone(),
        PairingPolicy {
            max_attempts: 1,
            ..Default::default()
        },
    );
    let snapshot = server.snapshot();
    assert!(pair_client(
        &mac.identity,
        &mt,
        snapshot.listeners[0],
        &snapshot.code,
        "Mac",
        || panic!("key mismatch reached approval")
    )
    .await
    .is_err());
    wait(&server, "closed").await;
    assert!(mt.list().unwrap().is_empty());
    assert!(wt.list().unwrap().is_empty());
}

#[tokio::test]
async fn failed_windows_trust_write_rolls_back_only_new_mac_pin() {
    for existing in [false, true] {
        let mac = setup_identity("pair-write-mac");
        let win = setup_identity("pair-write-win");
        let mt = TrustStore::open(&mac.dir).unwrap();
        let wt = TrustStore::open(&win.dir).unwrap();
        if existing {
            mt.add_der(win.identity.certificate_der.as_ref()).unwrap();
        }
        // A directory at the target forces the real atomic rename to fail.
        std::fs::create_dir(wt.stored_pem_path(&mac.fp_hex)).unwrap();
        let server = offer(win.identity, wt.clone(), PairingPolicy::default());
        let snapshot = server.snapshot();
        let mt_client = mt.clone();
        let client = tokio::spawn(async move {
            pair_client(
                &mac.identity,
                &mt_client,
                snapshot.listeners[0],
                &snapshot.code,
                "Mac",
                || {},
            )
            .await
        });
        let pending = wait(&server, "pending").await;
        server.decide(&pending.request_id, true).unwrap();
        assert!(client.await.unwrap().is_err());
        wait(&server, "closed").await;
        assert_eq!(mt.is_trusted_hex(&win.fp_hex).unwrap(), existing);
        assert!(wt.list().unwrap().is_empty());
    }
}
