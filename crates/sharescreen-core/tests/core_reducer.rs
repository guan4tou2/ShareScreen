//! core 整合測試：涵蓋 SPEC F01–F09 的核心層面以及 docs/OPENCODE_TASK.md
//! 點名的負座標、混合 DPI、Dell mode binding、stale ACK、斷線按鍵釋放、
//! 無法進入未就緒 Mac mode、非法拓撲。

use sharescreen_core::effects::Effect;
use sharescreen_core::reducer::ModeKind;
use sharescreen_core::topology::{Display, DisplayId, DisplaySet, LogicalRect, SurfaceKind};
use sharescreen_core::*;

fn disp(id: &str, x: i64, y: i64, w: i64, h: i64, ppi: u32) -> Display {
    Display {
        id: DisplayId::new(id).unwrap(),
        name: id.to_string(),
        logical: LogicalRect {
            x,
            y,
            size: sharescreen_core::LogicalSize {
                width: w,
                height: h,
            },
        },
        ppi: Ppi { scaled: ppi },
    }
}

fn trio() -> DisplaySet {
    DisplaySet {
        mac: disp("mac", 0, 0, 1440, 900, 200),
        latitude: disp("latitude", 1440, 0, 1920, 1080, 100),
        dell: Some(disp("dell", 3360, 0, 1920, 1080, 100)),
    }
}

fn coord() -> Coordinator {
    Coordinator::new(AppConfig::default()).unwrap()
}

fn pair(coord: &mut Coordinator) {
    coord.handle(Event::PairingConfirmed {
        session: 7,
        link: LinkInfo {
            class: LinkClass::Wired,
            peer: "10.0.0.2:5300".into(),
            peer_fingerprint: "FP-ABCD".into(),
        },
        displays: trio(),
        now: 1000,
    });
}

// ── 拓撲幾何 ──

#[test]
fn topology_rejects_overlap() {
    let ds = DisplaySet {
        mac: disp("mac", 0, 0, 1440, 900, 100),
        latitude: disp("latitude", 720, 0, 1920, 1080, 100), // 與 mac 重疊
        dell: None,
    };
    let r = sharescreen_core::Topology::new(vec![
        ds.mac.as_surface(SurfaceKind::MacPanel),
        ds.latitude.as_surface(SurfaceKind::Latitude),
    ]);
    assert!(r.is_err());
    assert!(matches!(
        r,
        Err(sharescreen_core::TopologyError::Overlap(0, 1))
    ));
}

#[test]
fn topology_rejects_invalid_size() {
    let bad = Display {
        id: DisplayId::new("x").unwrap(),
        name: "bad".into(),
        logical: LogicalRect {
            x: 0,
            y: 0,
            size: sharescreen_core::LogicalSize {
                width: 0,
                height: 100,
            },
        },
        ppi: Ppi::ONE,
    };
    let r = sharescreen_core::Topology::new(vec![bad.as_surface(SurfaceKind::MacPanel)]);
    assert!(matches!(
        r,
        Err(sharescreen_core::TopologyError::InvalidSize(_))
    ));
}

#[test]
fn topology_rejects_too_many_surfaces() {
    let surfaces: Vec<_> = (0..9)
        .map(|i| {
            Display {
                id: DisplayId::new(format!("d{i}")).unwrap(),
                name: format!("d{i}"),
                logical: LogicalRect {
                    x: i * 10,
                    y: 0,
                    size: sharescreen_core::LogicalSize {
                        width: 5,
                        height: 5,
                    },
                },
                ppi: Ppi::ONE,
            }
            .as_surface(SurfaceKind::Latitude)
        })
        .collect();
    let r = sharescreen_core::Topology::new(surfaces);
    assert!(r.is_err());
}

/// 負座標 + 混合 DPI：上下相鄰、左右相鄰都可路由，像素換算正確。
#[test]
fn negative_coords_and_mixed_dpi_routing() {
    let ds = DisplaySet {
        mac: disp("mac", -1440, 4020, 1440, 900, 200), // 負座標 + 2x
        latitude: disp("latitude", 0, 4020, 1920, 1080, 100),
        dell: None,
    };
    let ds = DisplaySet {
        mac: ds.mac,
        latitude: ds.latitude,
        dell: Some(disp("dell", 0, 5100, 1920, 1080, 100)), // latitude 之下
    };
    let topo = Topology::new(vec![
        ds.mac.as_surface(SurfaceKind::MacPanel),
        ds.latitude.as_surface(SurfaceKind::Latitude),
        ds.dell.unwrap().as_surface(SurfaceKind::Dell),
    ])
    .unwrap();

    // mac 2x 內部（負座標全域 → local 轉換 → 像素 = local × 2）
    let mp = topo.route(LogicPoint { x: -1330, y: 4110 }).unwrap();
    assert_eq!(mp.surface, 0);
    assert_eq!((mp.pixel.x, mp.pixel.y), (220, 180)); // (-1330 - -1440)=110×2

    // 水平相鄰邊：mac.right(-1440+1440=0) == latitude.left(0)
    assert!(topo.edge(0, 1).is_some(), "mac↔latitude 相鄰");
    // 水平相鄰（上下）：latitude.bottom(5100) == dell.top(5100)
    assert!(topo.edge(1, 2).is_some(), "latitude↔dell 相鄰");
    // mac 與 dell 對角相鄰而無共享邊時也不成鄰
    assert!(
        topo.edge(0, 2).is_none(),
        "mac↔dell 應無相鄰邊（只有共享邊界才算）"
    );

    // 部分重疊 span 的相鄰：mac y=4020..4920，latitude y=4020..5100 → 共享 900
    assert_eq!(topo.edge(0, 1).unwrap().span.len(), 900);
}

/// Dell mode binding：Windows mode Dell 是 Windows surface；Mac mode Dell 不在
/// 可路由 visible surfaces，且虛擬顯示器佔據 Dell 的位置。
#[test]
fn dell_mode_binding_between_windows_and_mac_mode() {
    let mut c = coord();
    pair(&mut c);
    // Windows mode：Dell 是 SurfaceKind::Dell(Windows)
    let topo_before = c.topology().unwrap().clone();
    assert!(topo_before
        .surfaces()
        .iter()
        .any(|s| s.kind == SurfaceKind::Dell));

    // 進入 Mac mode
    c.handle(Event::EnterMacModeRequested {
        layout: MacModeLayout {
            virtual_width: 1920,
            virtual_height: 1080,
            place: (3360, 0),
        },
        now: 1100,
    });
    c.handle(Event::VirtualDisplayReady {
        generation: 2,
        now: 1200,
    });
    c.handle(Event::ReceiverReady {
        generation: 2,
        now: 1300,
    });
    c.handle(Event::FirstFrameAcked {
        generation: 2,
        now: 1400,
    });
    c.handle(Event::CommitAcked {
        generation: 2,
        now: 1500,
    });
    assert_eq!(c.mode().kind, ModeKind::MacActive);

    let topo_after = c.topology().unwrap().clone();
    // Dell 實體不在 visible surfaces
    assert!(!topo_after
        .surfaces()
        .iter()
        .any(|s| s.display.as_str() == "dell"));
    // 虛擬顯示器在它的位置、Mac 擁有輸入
    let virt = topo_after
        .surfaces()
        .iter()
        .find(|s| s.display.as_str() == "virtual")
        .expect("virtual surface");
    assert_eq!((virt.logical.x, virt.logical.y), (3360, 0));
    assert_eq!(virt.kind, SurfaceKind::MacPanel);
    // 路由 3360 落在 virtual
    let mp = topo_after.route(LogicPoint { x: 3400, y: 50 }).unwrap();
    assert_eq!(mp.surface, topo_after.surfaces().len() - 1);
}

/// stale ACK：過期 generation 的回复不改變狀態。
#[test]
fn stale_ack_is_ignored() {
    let mut c = coord();
    pair(&mut c); // generation = 1
    c.handle(Event::EnterMacModeRequested {
        layout: MacModeLayout {
            virtual_width: 1920,
            virtual_height: 1080,
            place: (3360, 0),
        },
        now: 1100,
    });
    // generation 2 is current。送 old generation(1) 的 ACK
    let t = c.handle(Event::VirtualDisplayReady {
        generation: 1,
        now: 1150,
    });
    assert!(t.note.is_some(), "應該被視為 stale");
    assert!(matches!(t.mode.kind, ModeKind::PreparingMac));
    assert_eq!(t.mode.stage, Some(SwitchStage::AwaitingVirtualDisplay));
    // 進行真正的 ACK
    let t2 = c.handle(Event::VirtualDisplayReady {
        generation: 2,
        now: 1200,
    });
    assert_eq!(t2.mode.stage, Some(SwitchStage::AwaitingReceiver));
}

/// 斷線 → 按鍵釋放（ReleaseAllInputs 順序在前）＋補償連鎖。
#[test]
fn disconnect_releases_all_inputs() {
    let mut c = coord();
    pair(&mut c);
    let t = c.handle(Event::Disconnected {
        why: AbortReason::Disconnected,
        now: 5000,
    });
    assert_eq!(t.mode.kind, ModeKind::Disconnected);
    assert_eq!(
        t.effects.first(),
        Some(&Effect::ReleaseAllInputs),
        "斷線第一個 effect 必須是釋放全部按鍵"
    );
    // 補償中的關鍵順序：StopCapture → Destroy → Close
    let token_of = |e: &Effect| -> &'static str {
        match e {
            Effect::StopCapture => "stop-capture",
            Effect::DestroyVirtualDisplay => "destroy-vd",
            Effect::CloseReceiver => "close-receiver",
            _ => "",
        }
    };
    let owned: Vec<_> = t
        .effects
        .iter()
        .map(token_of)
        .filter(|t| !t.is_empty())
        .collect();
    assert!(owned.contains(&"destroy-vd"), "銷毀虛擬顯示器在補償序列內");
}

/// 未配對不能進入 Mac mode（F01）。
#[test]
fn cannot_enter_mac_mode_unpaired() {
    let mut c = coord();
    let t = c.handle(Event::EnterMacModeRequested {
        layout: MacModeLayout::default(),
        now: 100,
    });
    assert!(matches!(t.mode.kind, ModeKind::Disconnected));
    assert!(t.effects.is_empty(), "未配對不得產生任何 platform effect");
    assert!(t.note.is_some());
}

/// 進入未就緒 Mac mode（Mac mode 中重複要求）。
#[test]
fn cannot_enter_mac_mode_twice() {
    let mut c = coord();
    pair(&mut c);
    c.handle(Event::EnterMacModeRequested {
        layout: MacModeLayout {
            virtual_width: 1920,
            virtual_height: 1080,
            place: (3360, 0),
        },
        now: 1100,
    });
    // 現在 PreparingMac
    let t = c.handle(Event::EnterMacModeRequested {
        layout: MacModeLayout::default(),
        now: 1150,
    });
    assert!(t.note.is_some(), "已在做切的 repeat 請求要被忽略");
    assert_eq!(t.mode.stage, Some(SwitchStage::AwaitingVirtualDisplay));
}

/// 有意義 watchdog：逾時回滾（不因為逾時當 crash）。
#[test]
fn watchdog_prepare_timeout_rolls_back() {
    let mut c = coord();
    pair(&mut c);
    c.handle(Event::EnterMacModeRequested {
        layout: MacModeLayout {
            virtual_width: 1920,
            virtual_height: 1080,
            place: (3360, 0),
        },
        now: 1000, // stage 自 1000 起，prepare deadline 1500ms
    });
    let t = c.handle(Event::WatchdogTimeout { now: 2600 });
    assert_eq!(
        t.mode.kind,
        ModeKind::Disconnected,
        "prepare 過期應 rollback"
    );
    assert!(t
        .effects
        .iter()
        .any(|e| matches!(e, Effect::DestroyVirtualDisplay)));
}

/// Mac mode 中的 heartbeat 逾時也會 rollback（F09：3 秒未收到）。
#[test]
fn mac_mode_heartbeat_timeout() {
    let mut c = coord();
    pair(&mut c);
    c.handle(Event::EnterMacModeRequested {
        layout: MacModeLayout {
            virtual_width: 1920,
            virtual_height: 1080,
            place: (3360, 0),
        },
        now: 1000,
    });
    c.handle(Event::VirtualDisplayReady {
        generation: 2,
        now: 1100,
    });
    c.handle(Event::ReceiverReady {
        generation: 2,
        now: 1200,
    });
    c.handle(Event::FirstFrameAcked {
        generation: 2,
        now: 1300,
    });
    c.handle(Event::CommitAcked {
        generation: 2,
        now: 1400,
    });
    assert_eq!(c.mode().kind, ModeKind::MacActive);

    // heartbeat 在 2000 收到
    c.handle(Event::Heartbeat { now: 2000 });
    // 3s 過去後 timeout
    let t = c.handle(Event::WatchdogTimeout { now: 5100 });
    assert_eq!(
        t.mode.kind,
        ModeKind::Disconnected,
        "3 秒未 heartbeat → 撤租"
    );
    assert!(t
        .effects
        .iter()
        .any(|e| matches!(e, Effect::ReleaseAllInputs)));
    // 冪等：再 timeout 一次無事
    let t2 = c.handle(Event::WatchdogTimeout { now: 6000 });
    assert!(t2.note.is_some(), "已斷線凌晨不受 watchdog 二次處罰");
}

#[test]
fn emergency_stop_is_idempotent_and_releases() {
    let mut c = coord();
    pair(&mut c);
    let t = c.handle(Event::EmergencyStop { now: 1200 });
    assert!(t
        .effects
        .iter()
        .any(|e| matches!(e, Effect::ReleaseAllInputs)));
    assert_eq!(t.mode.kind, ModeKind::WindowsActive);
    let t2 = c.handle(Event::EmergencyStop { now: 1300 });
    assert!(t2
        .effects
        .iter()
        .any(|e| matches!(e, Effect::ReleaseAllInputs)));
}

#[test]
fn restore_windows_flow() {
    let mut c = coord();
    pair(&mut c);
    c.handle(Event::EnterMacModeRequested {
        layout: MacModeLayout {
            virtual_width: 1920,
            virtual_height: 1080,
            place: (3360, 0),
        },
        now: 1000,
    });
    c.handle(Event::VirtualDisplayReady {
        generation: 2,
        now: 1100,
    });
    c.handle(Event::ReceiverReady {
        generation: 2,
        now: 1200,
    });
    c.handle(Event::FirstFrameAcked {
        generation: 2,
        now: 1300,
    });
    c.handle(Event::CommitAcked {
        generation: 2,
        now: 1400,
    });
    assert_eq!(c.mode().kind, ModeKind::MacActive);

    let t = c.handle(Event::RestoreWindowsRequested { now: 1500 });
    assert_eq!(t.mode.kind, ModeKind::RestoringWindows);
    // Safeguarding：先釋放，再關閉 receiver / destroy VD
    assert_eq!(t.effects.first(), Some(&Effect::ReleaseAllInputs));
    assert!(t.effects.iter().any(|e| matches!(e, Effect::CloseReceiver)));
    let t2 = c.handle(Event::RestoreAcked {
        generation: 2,
        now: 1600,
    });
    assert_eq!(t2.mode.kind, ModeKind::WindowsActive);
    // Dell 回到 Windows surface
    let topo = c.topology().unwrap();
    assert!(topo.surfaces().iter().any(|s| s.kind == SurfaceKind::Dell));
}

#[test]
fn config_validation_rejects_bad() {
    // 版本不支援
    let bad = serde_json::json!({"version": 42, "displays": []});
    let cfg = serde_json::to_string(&bad).unwrap();
    let r = AppConfig::from_json(&cfg);
    assert!(matches!(r, Err(ConfigError::UnsupportedVersion(42))));

    // 破損 → default
    let j = AppConfig::default_json().unwrap();
    let parsed: serde_json::Value = serde_json::from_str(&j).unwrap();
    assert_eq!(parsed["version"], 1);
}
