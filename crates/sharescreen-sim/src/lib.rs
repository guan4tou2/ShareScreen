//! ShareScreen 模擬核心：行程內 loopback 驅動兩端 Coordinator。
//!
//! ⚠️ 模擬明示：所有「網路」只在本行程內傳遞（encode → bytes → decode 驗
//! 防呆），輸入不作用於任何真實 OS。真實 TLS 傳輸、SendInput、CGEvent 皆
//! 為平台 adapter 職責；見 README「實作狀態」。
//!
//! 示範情境：配對 → Windows 模式跨界輸入（含負座標／混合 DPI）→
//! Mac 模式原子切換（prepare→ready→首幀→commit）→ Mac 模式遠端輸入 →
//! 切回 Windows → 斷線按鍵釋放。

use serde::{Deserialize, Serialize};
use sharescreen_core::effects::{Effect, InputEvent, InputEventKind, MouseButton};
use sharescreen_core::reducer::ModeKind;
use sharescreen_core::topology::{Display, DisplayId, DisplaySet, LogicalRect, LogicalSize, Ppi};
use sharescreen_core::{
    AbortReason, AppConfig, Coordinator, Event, LinkClass, LinkInfo, MacModeLayout,
};
use sharescreen_protocol::codec;
use sharescreen_protocol::frames::{
    ControlMsg, Envelope, InputEvent as WireInput, InputKind, MouseButton as WireMouseButton,
    PROTOCOL_CURRENT,
};
use sharescreen_protocol::seq::Seq;

/// 單台顯示器 spec。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DemoDisplaySpec {
    /// 穩定 id（mac／latitude／dell）。
    pub id: String,
    /// x。
    pub x: i64,
    /// y。
    pub y: i64,
    /// 寬。
    pub w: i64,
    /// 高。
    pub h: i64,
    /// 縮放比 ×100。
    pub ppi: u32,
}

impl DemoDisplaySpec {
    fn to_display(&self) -> Result<Display, String> {
        let id = DisplayId::new(self.id.clone()).map_err(|e| e.to_string())?;
        if self.w <= 0 || self.h <= 0 {
            return Err(format!("非法顯示器尺寸：{}", self.id));
        }
        if self.ppi == 0 {
            return Err(format!("非法 ppi：{}", self.id));
        }
        Ok(Display {
            id,
            name: self.id.clone(),
            logical: LogicalRect {
                x: self.x,
                y: self.y,
                size: LogicalSize {
                    width: self.w,
                    height: self.h,
                },
            },
            ppi: Ppi { scaled: self.ppi },
        })
    }
}

fn demo_display(id: &str, x: i64, y: i64, w: i64, h: i64, ppi: u32) -> DemoDisplaySpec {
    DemoDisplaySpec {
        id: id.into(),
        x,
        y,
        w,
        h,
        ppi,
    }
}

/// Demo 佈局 spec。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DemoSpec {
    /// 三台裝置。
    pub displays: Vec<DemoDisplaySpec>,
    /// Mac mode 虛擬顯示器 layout。
    pub mac_layout: MacModeLayout,
}

impl Default for DemoSpec {
    /// MacBook + Latitude + Dell SE2722H：Dell 放在 Latitude 上方（負座標），
    /// Mac 為 2x、Windows 為 1x（混合 DPI）。
    fn default() -> Self {
        DemoSpec {
            displays: vec![
                demo_display("mac", 0, 0, 1512, 982, 200),
                demo_display("latitude", 1512, 0, 1920, 1080, 100),
                demo_display("dell", 1512, -1080, 1920, 1080, 100),
            ],
            mac_layout: MacModeLayout {
                virtual_width: 1920,
                virtual_height: 1080,
                place: (1512, -1080),
            },
        }
    }
}

impl DemoSpec {
    /// 轉為核心 DisplaySet（缺欄位回 Err）。
    pub fn display_set(&self) -> Result<DisplaySet, String> {
        let find = |k: &str| -> Result<&DemoDisplaySpec, String> {
            self.displays
                .iter()
                .find(|d| d.id == k)
                .ok_or_else(|| format!("spec 缺少顯示器 {k}"))
        };
        Ok(DisplaySet {
            mac: find("mac")?.to_display()?,
            latitude: find("latitude")?.to_display()?,
            dell: match find("dell") {
                Ok(d) => Some(d.to_display()?),
                Err(_) => None,
            },
        })
    }
}

/// 一行 demo log。
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct LogLine {
    /// 模擬毫秒。
    pub now: u64,
    /// side：meta / mac / win。
    pub side: String,
    /// token：simulation / effect / wire / note。
    pub token: String,
    /// detail。
    pub detail: String,
}

/// Demo 執行記錄（可序列化，便於展示與 auditable 斷言）。
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct DemoLog {
    /// 依序 log。
    pub lines: Vec<LogLine>,
}

impl DemoLog {
    /// 符合 token 的 log 行。
    pub fn token_lines(&self, token: &str) -> Vec<&LogLine> {
        self.lines.iter().filter(|l| l.token == token).collect()
    }
}

/// Effect 的可讀 token。
fn effect_token(e: &Effect) -> String {
    match e {
        Effect::SendMouseMove { surface, pixel } => {
            format!("sendinput move surface=#{surface} pixel={pixel:?}")
        }
        Effect::SendMouseButton { button, down } => format!(
            "sendinput mouse {:?} {}",
            button,
            if *down { "down" } else { "up" }
        ),
        Effect::SendScroll { delta } => format!("sendinput scroll dy={delta}"),
        Effect::SendKey { code, down } => format!(
            "sendinput key 0x{:X} {}",
            code,
            if *down { "down" } else { "up" }
        ),
        Effect::ReleaseAllInputs => "sendinput RELEASE-ALL".into(),
        Effect::CreateVirtualDisplay { width, height } => {
            format!("createVirtualDisplay {width}x{height}")
        }
        Effect::DestroyVirtualDisplay => "destroyVirtualDisplay".into(),
        Effect::OpenReceiver { target } => format!("openReceiver @ {target}"),
        Effect::CloseReceiver => "closeReceiver".into(),
        Effect::EnableEventTap => "enableEventTap".into(),
        Effect::DisableEventTap => "disableEventTap".into(),
        Effect::ConstrainCursor { rect } => format!("constrainCursor {rect:?}"),
        Effect::ReleaseCursorConstraint => "releaseCursorConstraint".into(),
        Effect::StartCapture => "startCapture (ScreenCaptureKit)".into(),
        Effect::StopCapture => "stopCapture".into(),
        Effect::ScheduleHeartbeat { interval } => format!("scheduleHeartbeat {interval}ms"),
        Effect::StartWatchdog { timeout } => format!("startWatchdog {timeout}ms"),
        Effect::StopWatchdog => "stopWatchdog".into(),
        Effect::UiState(ui) => format!("uiState [{}] {}", ui.state_token, ui.message),
        Effect::SaveConfig { json } => format!("saveConfig {} bytes", json.len()),
        Effect::RequestPermissions { permission } => {
            format!("requestPermissions {permission:?}")
        }
        Effect::Audit { message } => format!("audit {message}"),
        Effect::StopStream => "stopStream".into(),
        Effect::ApplyTopology { generation } => format!("applyTopology gen={generation}"),
        Effect::PostLocalInput { event } => format!("postLocalInput {event:?}"),
    }
}

/// Demo 驅動器：行程內兩端 Coordinator + 單調序號的 loopback wire。
pub struct DemoRun {
    mac: Coordinator,
    win: Coordinator,
    mac_seq: Seq,
    win_seq: Seq,
    now: u64,
    log: DemoLog,
}

impl DemoRun {
    /// 建構並完成配對。
    pub fn new(spec: &DemoSpec) -> Result<Self, String> {
        let mut mac = Coordinator::new(AppConfig::default()).map_err(|e| e.to_string())?;
        let mut win = Coordinator::new(AppConfig::default()).map_err(|e| e.to_string())?;
        let displays = spec.display_set()?;
        let link = LinkInfo {
            class: LinkClass::Loopback,
            peer: "loopback-sim".to_string(),
            peer_fingerprint: "sim-fingerprint".to_string(),
        };
        mac.handle(Event::PairingConfirmed {
            session: 1,
            link: link.clone(),
            displays: displays.clone(),
            now: 1000,
        });
        win.handle(Event::PairingConfirmed {
            session: 1,
            link,
            displays,
            now: 1000,
        });
        Ok(DemoRun {
            mac,
            win,
            mac_seq: Seq::new(),
            win_seq: Seq::new(),
            now: 1000,
            log: DemoLog { lines: Vec::new() },
        })
    }

    fn tick(&mut self, ms: u64) {
        self.now += ms;
    }

    fn note(&mut self, side: &str, token: &str, detail: impl Into<String>) {
        self.log.lines.push(LogLine {
            now: self.now,
            side: side.to_string(),
            token: token.to_string(),
            detail: detail.into(),
        });
    }

    /// 處理 mac 端事件，把 effects 記錄下來。
    pub fn mac_event(&mut self, e: Event) {
        self.now += 100;
        let t = self.mac.handle(e);
        if let Some(note) = t.note {
            self.note("mac", "note", note);
        }
        for e in t.effects {
            self.note("mac", "effect", effect_token(&e));
        }
    }

    /// 處理 win 端事件。
    pub fn win_event(&mut self, e: Event) {
        self.now += 100;
        let t = self.win.handle(e);
        if let Some(note) = t.note {
            self.note("win", "note", note);
        }
        for e in t.effects {
            self.note("win", "effect", effect_token(&e));
        }
    }

    /// 經 loopback wire 傳輸控制訊息（encode+decode 驗防呆）。
    pub fn wire_send(&mut self, side: &str, generation: u64, payload: ControlMsg) {
        self.now += 10;
        let seq_val = if side == "mac" {
            let s = &mut self.mac_seq;
            let next = s.last() + 1;
            let r = s.accept(next);
            let _ = r;
            next
        } else {
            let s = &mut self.win_seq;
            let next = s.last() + 1;
            let r = s.accept(next);
            let _ = r;
            next
        };
        let env = Envelope {
            protocol: PROTOCOL_CURRENT,
            session_id: 1,
            generation,
            seq: seq_val,
            payload,
        };
        match codec::encode(&env).and_then(|bytes| {
            let n = bytes.len();
            codec::decode_wire(&bytes).map(|_| n)
        }) {
            Ok(n) => {
                self.note(side, "wire", format!("loopback {n} bytes"));
            }
            Err(e) => self.note(side, "wire-error", e.to_string()),
        }
    }

    /// 結束，回傳 log。
    pub fn finish(self) -> DemoLog {
        DemoLog {
            lines: self.log.lines,
        }
    }
}

/// 預設佈局 demo（使能）。
pub fn run_default_demo() -> DemoLog {
    run_demo(&DemoSpec::default())
}

/// 執行完整 demo（可指定佈局）。
pub fn run_demo(spec: &DemoSpec) -> DemoLog {
    let mut run = match DemoRun::new(spec) {
        Ok(r) => r,
        Err(err) => {
            return DemoLog {
                lines: vec![LogLine {
                    now: 0,
                    side: "meta".into(),
                    token: "error".into(),
                    detail: format!("無法建立 demo：{err}"),
                }],
            };
        }
    };
    run.note(
        "meta",
        "simulation",
        "SIMULATION ONLY — loopback transport，無真實網路或 OS 輸入注入",
    );

    // ── Windows 模式：Mac 面板內（不注入）
    run.tick(100);
    run.mac_event(Event::LocalInput {
        event: InputEvent {
            kind: InputEventKind::MouseMove,
            point: Some((500, 300)),
        },
        now: run.now,
    });
    run.note(
        "meta",
        "state",
        "Windows 模式：滑鼠在 Mac 面板 → 本機，不注入",
    );

    // ── 跨界到 Latitude（x > 1512）
    run.tick(100);
    run.mac_event(Event::LocalInput {
        event: InputEvent {
            kind: InputEventKind::MouseMove,
            point: Some((1600, 300)),
        },
        now: run.now,
    });
    let mac_gen = run.mac.generation().unwrap_or(1);
    run.wire_send(
        "mac",
        mac_gen,
        ControlMsg::Input(WireInput {
            kind: InputKind::MouseMove { x: 88, y: 300 },
            generation: mac_gen,
            monitor: None,
        }),
    );
    run.note(
        "win",
        "inject",
        "Agent 收到 Input(MouseMove) → SendInput absolute move",
    );

    // 按下左鍵
    run.tick(100);
    run.mac_event(Event::LocalInput {
        event: InputEvent {
            kind: InputEventKind::MouseButton {
                button: MouseButton::Left,
                down: true,
            },
            point: Some((1601, 300)),
        },
        now: run.now,
    });
    run.wire_send(
        "mac",
        mac_gen,
        ControlMsg::Input(WireInput {
            kind: InputKind::MouseButton {
                button: WireMouseButton::Left,
                down: true,
            },
            generation: mac_gen,
            monitor: None,
        }),
    );

    // ── 進入 Mac mode：prepare → ready → first-frame → commit
    run.tick(200);
    run.mac_event(Event::EnterMacModeRequested {
        layout: spec.mac_layout.clone(),
        now: run.now,
    });
    let mac_gen2 = run.mac.generation().unwrap_or(1);
    run.wire_send(
        "mac",
        mac_gen2,
        ControlMsg::PrepareMode(sharescreen_protocol::frames::PrepareMode {
            width: spec.mac_layout.virtual_width,
            height: spec.mac_layout.virtual_height,
            fps: 60,
            receiver_fullscreen: true,
        }),
    );
    run.note(
        "win",
        "inject",
        "Agent 收到 PrepareMode → 建立 receiver → 回 Ready（wire）",
    );

    run.tick(200);
    run.wire_send(
        "win",
        mac_gen2,
        ControlMsg::Ready {
            generation: mac_gen2,
        },
    );
    run.note(
        "mac",
        "note",
        "Mac 收到 Ready（虛擬顯示器已於 EnterMacModeRequested 時建立）",
    );
    run.tick(100);
    run.mac_event(Event::VirtualDisplayReady {
        generation: mac_gen2,
        now: run.now,
    });
    run.mac_event(Event::ReceiverReady {
        generation: mac_gen2,
        now: run.now,
    });

    // 首幀 ack → commit
    run.tick(300);
    run.mac_event(Event::FirstFrameAcked {
        generation: mac_gen2,
        now: run.now,
    });
    run.note("win", "note", "Agent 解碼首幀（wire 首幀 ACK → mac）");
    run.wire_send(
        "win",
        mac_gen2,
        ControlMsg::Ready {
            generation: mac_gen2,
        }, // sim：Ready 即首幀 ACK 之簡化
    );
    run.wire_send(
        "mac",
        mac_gen2,
        ControlMsg::CommitMode(sharescreen_protocol::frames::CommitMode {
            generation: mac_gen2,
        }),
    );
    run.tick(150);
    run.note(
        "win",
        "inject",
        "Agent 變更 Dell 路由（接收視窗）→ CommitAcked（wire）",
    );
    run.wire_send(
        "win",
        mac_gen2,
        ControlMsg::CommitMode(sharescreen_protocol::frames::CommitMode {
            generation: mac_gen2,
        }),
    );
    run.mac_event(Event::CommitAcked {
        generation: mac_gen2,
        now: run.now,
    });
    run.note(
        "meta",
        "state",
        format!("mac-side mode = {:?}", run.mac.mode().kind),
    );

    // ── Mac 模式下的遠端輸入（來自 Dell 的 receiver，屬虛擬顯示器）
    if run.mac.mode().kind == ModeKind::MacActive {
        run.tick(100);
        run.wire_send(
            "win",
            mac_gen2,
            ControlMsg::Input(WireInput {
                kind: InputKind::MouseMove { x: 100, y: 40 },
                generation: mac_gen2,
                monitor: None,
            }),
        );
        run.mac_event(Event::RemoteInput {
            event: InputEvent {
                kind: InputEventKind::MouseMove,
                point: Some((1612, -1040)),
            },
            now: run.now,
        });
    }

    // ── 切回 Windows
    run.tick(200);
    let restore_gen = run.mac.generation().unwrap_or(1);
    run.mac_event(Event::RestoreWindowsRequested { now: run.now });
    run.note(
        "win",
        "inject",
        "Agent 收到 ReleaseAll → SendInput key-up 與退出 receiver 全螢幕",
    );
    run.wire_send(
        "mac",
        restore_gen,
        ControlMsg::ReleaseAll {
            generation: restore_gen,
            returning_to_mac: false,
        },
    );
    run.tick(200);
    run.wire_send(
        "win",
        restore_gen,
        ControlMsg::Abort {
            generation: restore_gen,
            reason: "restore-acked".into(),
        },
    );
    run.mac_event(Event::RestoreAcked {
        generation: restore_gen,
        now: run.now,
    });
    run.note(
        "meta",
        "state",
        format!("mac-side mode = {:?}", run.mac.mode().kind),
    );

    // ── 斷線
    run.tick(1000);
    run.mac_event(Event::Disconnected {
        why: AbortReason::Disconnected,
        now: run.now,
    });
    run.note("meta", "state", "已斷線，mac 端釋放全部遠端按鍵");

    run.finish()
}
