//! F12（排列編輯）+ 整合檢查的 regression tests：
//! 1. 嚴格階段轉移（ReceiverReady 不可以跳過 VirtualDisplayReady；
//!    延遲 VirtualDisplayReady 不能倒退階段）。
//! 2. LogicalRect／topology 拒絕極端數值與不合法 ppi。
//! 3. WatchdogConfig 溢位安全（checked 與合理上限）。
//! 4. CursorMover stateful crossing 禁止跳過空隙或非相鄰螢幕。
//!
//! 加上 F12 功能：拖曳、吸附、套用／取消／還原預設／保存、重疊與
//! 不連通拒絕。

use sharescreen_core::arrange::{ArrangeBlock, ArrangeEdit, ArrangeError};
use sharescreen_core::config::AppConfig;
use sharescreen_core::effects::Effect;
use sharescreen_core::lease::WatchdogConfig;
use sharescreen_core::reducer::ModeKind;
use sharescreen_core::topology::SurfaceKind;
use sharescreen_core::topology::{
    CursorMover, Display, DisplayId, DisplaySet, LogicPoint, LogicalRect, LogicalSize, Ppi,
    Topology, TopologyError,
};
use sharescreen_core::*;

fn disp(id: &str, x: i64, y: i64, w: i64, h: i64, ppi: u32) -> Display {
    Display {
        id: DisplayId::new(id).unwrap(),
        name: id.to_string(),
        logical: LogicalRect {
            x,
            y,
            size: LogicalSize {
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
        dell: Some(disp("dell", 1440, -1080, 1920, 1080, 100)),
    }
}

// ── 1. 嚴格階段轉移 ──

fn paired_entering(coord: &mut Coordinator) -> u64 {
    coord.handle(Event::PairingConfirmed {
        session: 7,
        link: LinkInfo {
            class: LinkClass::Wired,
            peer: "10.0.0.2".into(),
            peer_fingerprint: "FP".into(),
        },
        displays: trio(),
        now: 1000,
    });
    coord.handle(Event::EnterMacModeRequested {
        layout: MacModeLayout {
            virtual_width: 1920,
            virtual_height: 1080,
            place: (1440, -1080),
        },
        now: 1100,
    });
    coord.generation().unwrap()
}

/// ReceiverReady 直接到來（未先 VirtualDisplayReady）必須被拒。
#[test]
fn receiver_ready_cannot_skip_virtual_display_ready() {
    let mut c = Coordinator::new(AppConfig::default()).unwrap();
    let gen = paired_entering(&mut c);
    let t = c.handle(Event::ReceiverReady {
        generation: gen,
        now: 1200,
    });
    assert!(t.note.is_some(), "跳階的 ReceiverReady 要被拒");
    assert_eq!(
        t.mode.stage,
        Some(sharescreen_core::SwitchStage::AwaitingVirtualDisplay)
    );
    // 之後依序推進仍可成功
    let t1 = c.handle(Event::VirtualDisplayReady {
        generation: gen,
        now: 1210,
    });
    assert_eq!(
        t1.mode.stage,
        Some(sharescreen_core::SwitchStage::AwaitingReceiver)
    );
}

/// 延遲抵達的 VirtualDisplayReady 不能把已到 AwaitingReceiver 的階段倒退。
#[test]
fn late_virtual_display_ready_cannot_regress() {
    let mut c = Coordinator::new(AppConfig::default()).unwrap();
    let gen = paired_entering(&mut c);
    c.handle(Event::VirtualDisplayReady {
        generation: gen,
        now: 1200,
    });
    c.handle(Event::ReceiverReady {
        generation: gen,
        now: 1300,
    });
    // 延遲的 VirtualDisplayReady
    let t = c.handle(Event::VirtualDisplayReady {
        generation: gen,
        now: 1400,
    });
    assert!(t.note.is_some(), "倒退要被拒");
    assert_eq!(
        t.mode.stage,
        Some(sharescreen_core::SwitchStage::AwaitingFirstFrame)
    );
}

/// FirstFrameAcked 只能在 AwaitingFirstFrame；CommitAcked 只能在 Committing。
#[test]
fn commit_acked_required_proper_stage() {
    let mut c = Coordinator::new(AppConfig::default()).unwrap();
    let gen = paired_entering(&mut c);
    // 直接 commit-acked（stage 是 AwaitingVirtualDisplay）拒絕
    let t = c.handle(Event::CommitAcked {
        generation: gen,
        now: 1200,
    });
    assert!(t.note.is_some());
    assert_eq!(c.mode().kind, ModeKind::PreparingMac);
}

// ── 2. 極端數值拒絕 ──

#[test]
fn topology_rejects_overflow_coordinates() {
    // i64 準備加法溢位
    let bad = Display {
        id: DisplayId::new("bad").unwrap(),
        name: "bad".into(),
        logical: LogicalRect {
            x: i64::MAX - 10,
            y: 0,
            size: LogicalSize {
                width: 100,
                height: 100,
            },
        },
        ppi: Ppi::ONE,
    };
    let r = Topology::new(vec![bad.as_surface(SurfaceKind::MacPanel)]);
    assert!(matches!(r, Err(TopologyError::UnsafeGeometry(_))));
}

#[test]
fn topology_rejects_invalid_ppi() {
    let zero = disp("zig", 0, 0, 500, 500, 0);
    let r = Topology::new(vec![zero.as_surface(SurfaceKind::MacPanel)]);
    assert!(matches!(r, Err(TopologyError::InvalidPpi(_))));
    let too_big = disp("big", 0, 0, 500, 500, 100000);
    let r = Topology::new(vec![too_big.as_surface(SurfaceKind::MacPanel)]);
    assert!(matches!(r, Err(TopologyError::InvalidPpi(_))));
    // 合法範圍 (100) 可通過
    let ok = disp("ok", 0, 0, 500, 500, 200);
    assert!(Topology::new(vec![ok.as_surface(SurfaceKind::MacPanel)]).is_ok());
}

// ── 3. WatchdogConfig 溢位安全 ──

#[test]
fn watchdog_checked_overflow_and_caps() {
    // heartbeat = u64::MAX 會使 heartbeat*2 溢位；is_sane 必須拒絕。
    let mut w = WatchdogConfig {
        heartbeat_interval: u64::MAX,
        lease_timeout: u64::MAX,
        prepare_deadline: 100,
        first_frame_deadline: 100,
        commit_deadline: 100,
    };
    assert!(!w.is_sane(), "u64 極值 heartbeat 不可以是 sane");
    // heartbeat 太大（> MAX_INTERVAL）也要拒
    w.heartbeat_interval = 70_000;
    w.lease_timeout = 70_000 * 2;
    assert!(!w.is_sane());
    // deadline 過大拒絕
    let w2 = WatchdogConfig {
        commit_deadline: 1_000_000_000,
        ..Default::default()
    };
    assert!(!w2.is_sane());
    // 正常 default 是 sane
    assert!(WatchdogConfig::default().is_sane());
}

// ── 4. CursorMover stateful crossing ──

#[test]
fn cursor_mover_moves_within_surface() {
    let ds = trio();
    let topo = Topology::new(vec![
        ds.mac.as_surface(SurfaceKind::MacPanel),
        ds.latitude.as_surface(SurfaceKind::Latitude),
        ds.dell.clone().unwrap().as_surface(SurfaceKind::Dell),
    ])
    .unwrap();
    let mut m = CursorMover::new(&topo, LogicPoint { x: 100, y: 500 }).unwrap();
    let step = m.step(&topo, LogicPoint { x: 200, y: 600 });
    assert_eq!(step.how, "moved");
    assert_eq!(step.to, LogicPoint { x: 200, y: 600 });
    assert_eq!(step.surface, Some(0));
}

/// 空隙（mac 與 dell 在 latitude 右側無對接）不可直接跳。
#[test]
fn cursor_mover_blocks_gap_jump() {
    // 布局：mac 在 (0,0,100,100)；latitude 在 (200,0,100,100)（中間有 gap）；
    // target 在 latitude 內部。從 mac 進至 latitude 需跨過空隙 block。
    let ds = DisplaySet {
        mac: disp("mac", 0, 0, 100, 100, 100),
        latitude: disp("latitude", 200, 0, 100, 100, 100 /* gap 100 px */),
        dell: None,
    };
    let topo = Topology::new(vec![
        ds.mac.as_surface(SurfaceKind::MacPanel),
        ds.latitude.as_surface(SurfaceKind::Latitude),
    ])
    .unwrap();
    let mut m = CursorMover::new(&topo, LogicPoint { x: 50, y: 50 }).unwrap();
    let step = m.step(&topo, LogicPoint { x: 250, y: 50 });
    // 無共享邊界（gap）不可跳，clamp 在 mac 內
    assert!(matches!(step.how, "blocked" | "clamped"));
    assert!(step.to.x < 100, "停在 mac 邊界之內");
    assert_eq!(step.surface, Some(0));
}

/// 相鄰螢幕（無 gap）可通過。
#[test]
fn cursor_mover_crosses_adjacent() {
    let ds = DisplaySet {
        mac: disp("mac", 0, 0, 100, 100, 100),
        latitude: disp("latitude", 100, 0, 100, 100, 100),
        dell: None,
    };
    let topo = Topology::new(vec![
        ds.mac.as_surface(SurfaceKind::MacPanel),
        ds.latitude.as_surface(SurfaceKind::Latitude),
    ])
    .unwrap();
    let mut m = CursorMover::new(&topo, LogicPoint { x: 50, y: 50 }).unwrap();
    let step = m.step(&topo, LogicPoint { x: 150, y: 60 });
    assert_eq!(step.how, "moved");
    assert_eq!(step.surface, Some(1), "跨到 latitude");
    assert_eq!(step.to, LogicPoint { x: 150, y: 60 });
}

// ── F12：拖曳、吸附、套用／取消／還原預設／保存 ──

fn block(id: &str, x: i64, y: i64, w: i64, h: i64, dell: bool) -> ArrangeBlock {
    ArrangeBlock {
        id: DisplayId::new(id).unwrap(),
        name: id.to_string(),
        width: w,
        height: h,
        x,
        y,
        ppi: 100,
        dell,
    }
}

#[test]
fn arrange_edit_drag_and_snap() {
    let ds = trio();
    let mut ed = ArrangeEdit::new(&ds);
    // Mac 在 (0,0)。向右拖 30 px：與 latitude 左緣（1440）距離遠大於
    // SNAP_PX（mac 我們自身 left 對齊 0）→ 不吸附，位置 = 30。
    let mac_id = DisplayId::new("mac").unwrap();
    ed.drag(&mac_id, 30, 0).unwrap();
    let after = ed.working().blocks.iter().find(|b| b.id == mac_id).unwrap();
    assert_eq!(after.x, 30);
    // 反向少量拖曳：Mac 右緣距 Latitude 左緣 20px，應吸附回接觸位置。
    ed.drag(&mac_id, -10, 0).unwrap();
    let after = ed.working().blocks.iter().find(|b| b.id == mac_id).unwrap();
    assert_eq!(after.x, 0);
}

#[test]
fn arrange_rejects_overlap_and_disconnected() {
    // 重疊
    let blocks = vec![
        block("mac", 0, 0, 100, 100, false),
        block("latitude", 50, 0, 100, 100, false), // 與 mac 重疊
    ];
    let r = ArrangeEdit::validate_blocks(&blocks);
    assert!(matches!(r, Err(ArrangeError::Overlap(..))));

    // 不連通
    let blocks = vec![
        block("mac", 0, 0, 100, 100, false),
        block("latitude", 300, 0, 100, 100, false), // gap 100
    ];
    let r = ArrangeEdit::validate_blocks(&blocks);
    assert!(matches!(r, Err(ArrangeError::Disconnected)));
}

#[test]
fn arrange_apply_emits_ordered_safe_effects() {
    let ds = trio();
    let ed = ArrangeEdit::new(&ds);
    let cfg = AppConfig::default();
    let effects = ed.apply(5, &cfg, 7777).unwrap();
    // 先釋放輸入
    assert_eq!(effects.first(), Some(&Effect::ReleaseAllInputs));
    // 再 ApplyTopology 和 SaveConfig
    assert!(effects
        .iter()
        .any(|e| matches!(e, Effect::ApplyTopology { generation: 5 })));
    assert!(effects
        .iter()
        .any(|e| matches!(e, Effect::SaveConfig { .. })));
}

#[test]
fn arrange_cancel_returns_baseline() {
    let ds = trio();
    let mut ed = ArrangeEdit::new(&ds);
    let baseline = ed.baseline().clone();
    let mac_id = DisplayId::new("mac").unwrap();
    ed.drag(&mac_id, 3, 0).unwrap();
    ed.cancel();
    assert_eq!(*ed.working(), baseline);
}

/// 邊緣吸附：靠近相鄰邊界時 shift 被改拉回。
#[test]
fn arrange_snap_pulls_to_edge() {
    let mac = block("mac", 0, 0, 100, 100, false);
    let lat = block("latitude", 200, 0, 100, 100, false);
    let others = vec![lat];
    let (dx, _dy) = sharescreen_core::arrange::snap_delta(&mac, &others, 180, 10);
    // mac 欲至 x=180；自身 left=0 需走路>=SNAP_PX 之鄰邊才吸：
    // 沒有的自我；吸 lat.left=200 需要 20 < SNAP_PX → 吸附成 x=200
    assert_eq!(mac.x + dx, 200, "吸附至 latitude 左側");
}

#[test]
fn arrange_layout_negative_coords_accepted() {
    let blocks = vec![
        block("dell", 0, -1080, 1920, 1080, true),
        block("mac", 0, 0, 1512, 982, false),
        block("latitude", 1512, 0, 1920, 1080, false),
    ];
    let r = ArrangeEdit::validate_blocks(&blocks);
    assert!(r.is_ok(), "負座標且上下排列應合法");
}

/// compute_drag：吸附或原始位會撞到鄰居時必須保持最後合法位置（不產生重疊）。
#[test]
fn arrange_drag_never_produces_overlap() {
    // mac 在 (0,0,1800x1125)，latitude 在 (1800,0)。
    let mut blocks = vec![
        block("mac", 0, 0, 1800, 1125, false),
        block("latitude", 1800, 0, 1800, 1125, false),
    ];
    // 向右 +40：吸附位與原始位皆會撞 lat.left → 必須保持原位。
    sharescreen_core::arrange::compute_drag(&mut blocks, 0, 40, 0);
    assert_eq!(blocks[0].x, 0, "向右撞到相鄰螢幕 → 不可移");
    // 但向上（自由空間）可動
    sharescreen_core::arrange::compute_drag(&mut blocks, 0, 0, 40);
    assert_eq!(blocks[0].y, 40, "向上沒有阻擋 → 可移");
    // 縮小欄位不適用此測試 — 驗證仍一致
    ArrangeEdit::validate_blocks(&blocks).expect("移動後仍合法");
}
