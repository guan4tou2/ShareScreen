//! sim 整合測試：跑 demo 並斷言關鍵效果順序與模擬明示。

use sharescreen_sim::{run_default_demo, run_demo, DemoSpec};

#[test]
fn default_demo_reaches_mac_active_and_returns() {
    let log = run_default_demo();
    // 明示模擬
    assert!(
        log.lines
            .iter()
            .any(|l| l.token == "simulation" && l.detail.contains("SIMULATION")),
        "必須註明 SIMULATION ONLY"
    );
    // 進入 Mac mode
    assert!(log
        .lines
        .iter()
        .any(|l| l.token == "state" && l.detail.contains("MacActive")));
    // 切回 Windows
    assert!(log
        .lines
        .iter()
        .any(|l| l.token == "state" && l.detail.contains("WindowsActive")));
    // 斷線有 RELEASE-ALL
    assert!(log.lines.iter().any(|l| l.detail.contains("RELEASE-ALL")));
    // 補償序列在斷線時明確存在
    assert!(log
        .lines
        .iter()
        .any(|l| l.detail.contains("destroyVirtualDisplay")));
}

#[test]
fn demo_with_custom_spec() {
    let spec = DemoSpec::default();
    let log = run_demo(&spec);
    // 虛擬顯示器建立帶 spec 尺寸
    assert!(log
        .lines
        .iter()
        .any(|l| l.detail.contains("createVirtualDisplay 1920x1080")));
}
