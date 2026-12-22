import Foundation

/// What the workspace and the menu bar show for the current runtime state.
/// Pure: derived from `SetupReadiness`, so every surface tells the same story.
struct WorkspacePresentation: Equatable {
    enum Tone: Equatable { case neutral, busy, ready, active, warning }
    enum StepState: Equatable { case done, current, busy, pending }

    struct Step: Identifiable, Equatable {
        enum Kind: Equatable { case pair, connect, arrange, permission }
        let kind: Kind
        let title: String
        let state: StepState
        var id: String { title }
    }

    /// One line that says what is happening now.
    let headline: String
    /// Two to four characters for the status pill and the menu.
    let badge: String
    let tone: Tone
    /// SF Symbol for the menu bar, so the state is visible without opening anything.
    let menuSymbol: String
    let steps: [Step]
    /// Pairing, connection, arrangement and the control permission are all in place.
    let setupComplete: Bool

    init(
        readiness: SetupReadiness, remoteOwnership: Bool, hasIssue: Bool, textOnly: Bool = false, reverse: Bool = false
    ) {
        if reverse {
            headline = readiness.connection == "connected" ? "已允許 對方控制本機" : "正在交換鍵鼠方向"
            badge = readiness.connection == "connected" ? "已允許" : WorkspaceUI.phaseConnecting
            tone = .active
            menuSymbol = "keyboard"
            steps = []
            setupComplete = true
            return
        }
        if textOnly && readiness.connection == "connected" {
            headline = "僅剪貼簿連線"
            badge = WorkspaceUI.phaseConnected
            tone = .ready
            menuSymbol = "doc.on.clipboard"
            steps = []
            setupComplete = true
            return
        }
        let step = readiness.step
        let connected = readiness.connection == "connected"
        let macMode = readiness.videoPhase == "active"
        switch step {
        case .controlling:
            headline = remoteOwnership ? "正在操作對方電腦" : (macMode ? WorkspaceUI.macModeActive : "鍵鼠控制已啟用")
            badge = WorkspaceUI.phaseControlling
            tone = .active
            menuSymbol = remoteOwnership ? "cursorarrow.motionlines" : "cursorarrow"
        case .switching:
            headline = WorkspaceUI.switchingMode
            badge = WorkspaceUI.phaseSwitching
            tone = .busy
            menuSymbol = "display.2"
        case .pairing:
            headline = "正在與裝置配對"
            badge = WorkspaceUI.phasePairing
            tone = .busy
            menuSymbol = "display"
        case .pair:
            headline = "尚未配對裝置"
            badge = WorkspaceUI.phaseUnpaired
            tone = .neutral
            menuSymbol = "display"
        case .connecting:
            headline = WorkspaceUI.connectingDevice
            badge = WorkspaceUI.phaseConnecting
            tone = .busy
            menuSymbol = "display"
        case .connect:
            let failed = hasIssue || readiness.connection == "error"
            headline = failed ? "與對方的連線中斷" : WorkspaceUI.notConnectedToDevice
            badge = failed ? WorkspaceUI.phaseDisconnected : WorkspaceUI.linkNone
            tone = failed ? .warning : .neutral
            menuSymbol = failed ? "display.trianglebadge.exclamationmark" : "display"
        case .arrange:
            headline = "請確認螢幕排列"
            badge = "待設定"
            tone = .neutral
            menuSymbol = "display.2"
        case .permission:
            headline = "需要鍵鼠控制權限"
            badge = "待授權"
            tone = .warning
            menuSymbol = "display.trianglebadge.exclamationmark"
        case .ready:
            headline = macMode ? "延伸桌面已顯示" : WorkspaceUI.readyToControl
            badge = "已就緒"
            tone = .ready
            menuSymbol = "display.2"
        }
        setupComplete = [.ready, .controlling, .switching].contains(step)

        func state(done: Bool, busy: Bool, current: Bool) -> StepState {
            if done { return .done }
            if busy { return .busy }
            return current ? .current : .pending
        }
        steps = [
            Step(
                kind: .pair, title: "配對裝置",
                state: state(done: readiness.paired, busy: step == .pairing, current: step == .pair)),
            Step(
                kind: .connect, title: "連線",
                state: state(done: connected, busy: step == .connecting, current: step == .connect)),
            Step(
                kind: .arrange, title: "排列螢幕",
                state: state(done: connected && readiness.arrangementReady, busy: false, current: step == .arrange)),
            Step(
                kind: .permission, title: "鍵鼠控制權限",
                state: state(done: readiness.accessibility, busy: false, current: step == .permission)),
        ]
    }
}

extension AppState {
    var workspacePresentation: WorkspacePresentation {
        WorkspacePresentation(
            readiness: setupReadiness, remoteOwnership: remoteOwnership, hasIssue: workspaceIssue != nil,
            textOnly: textSession, reverse: reverseRequested)
    }
    /// A display-mode transaction is in flight; mode and arrangement controls wait for it.
    var switchingMode: Bool { !["off", "error", "active"].contains(videoPhase) }
}
