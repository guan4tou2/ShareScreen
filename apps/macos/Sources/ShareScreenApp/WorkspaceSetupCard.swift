import SwiftUI

/// The four things that must be true before control can start. Shown until all
/// are done; only the current step carries an explanation and a button.
struct SetupCard: View {
    @ObservedObject var app: AppState
    let presentation: WorkspacePresentation
    @Binding var showPairing: Bool
    @Binding var showDevices: Bool
    let performNextStep: () -> Void
    let openSettings: () -> Void
    private var readiness: SetupReadiness { app.setupReadiness }
    private var pairingBusy: Bool { ["connecting", "waiting_approval"].contains(app.pairingPhase) }

    var body: some View {
        DashboardCard {
            HStack {
                Text("開始使用").font(.headline)
                Spacer()
                Label(peerName, systemImage: "laptopcomputer").font(.callout).foregroundStyle(.secondary)
            }
            VStack(alignment: .leading, spacing: 8) {
                ForEach(presentation.steps) { step in SetupStepRow(step: step) }
            }
            if !presentation.setupComplete && !(readiness.step == .pair && pairingVisible) {
                Divider()
                Text(readiness.explanation).fixedSize(horizontal: false, vertical: true)
                HStack {
                    Button(readiness.button, action: performNextStep)
                        .buttonStyle(.borderedProminent).keyboardShortcut(.defaultAction).disabled(readiness.busy)
                    if app.connectionState != "disconnected" {
                        Button("中斷連線") { app.disconnect() }
                    }
                    if !app.expectedFingerprint.isEmpty && app.connectionState != "connected" && !readiness.busy {
                        Button("重新尋找 Windows") {
                            showDevices = true
                            app.findWindows()
                        }
                    }
                }
                if app.workspaceIssue == nil { Hint(app.connectionMessage) }
            }
            if pairingVisible {
                Divider()
                pairingForm
            } else if showDevices {
                Divider()
                pairedDevices
            }
        }
    }

    /// The pairing form is itself the action for the first step.
    private var pairingVisible: Bool { app.expectedFingerprint.isEmpty || showPairing }

    private var peerName: String {
        if !app.peerDisplayName.isEmpty { return app.peerDisplayName }
        return app.expectedFingerprint.isEmpty ? "尚未選擇 Windows" : "已配對的 Windows"
    }

    @ViewBuilder private var pairingForm: some View {
        Text("配對新的 Windows").font(.subheadline).bold()
        Text("1. Windows 顯示配對碼　2. 在這裡輸入　3. Windows 按允許").font(.callout)
        HStack {
            if app.discoveredWindows.isEmpty {
                Button("尋找 Windows") { app.findWindows() }.buttonStyle(.borderedProminent).disabled(pairingBusy)
            } else {
                Button("重新尋找") { app.findWindows() }.disabled(pairingBusy)
            }
            Hint(app.discoveryMessage)
        }
        ForEach(app.discoveredWindows) { device in
            HStack {
                Label(device.name, systemImage: "laptopcomputer")
                Spacer()
                Button("選擇") { app.chooseDiscovered(device) }.disabled(pairingBusy)
            }
        }
        DisclosureGroup("找不到電腦？手動輸入 Windows 位址") {
            TextField("Windows IPv4 位址", text: $app.remoteAddress).disabled(pairingBusy)
            Hint("位址顯示在 Windows 的連線詳情。")
        }
        HStack {
            TextField("六位配對碼", text: $app.pairingCode)
                .font(.system(.title2, design: .monospaced)).frame(maxWidth: 190).disabled(pairingBusy)
                .onChange(of: app.pairingCode) { value in
                    let digits = String(value.filter { $0.isASCII && $0.isNumber }.prefix(6))
                    if digits != value { app.pairingCode = digits }
                }
            Button("配對此 Windows") { app.beginQuickPair() }
                .disabled(
                    pairingBusy || app.pairingCode.count != 6 || PairingBridge.endpoints(app.remoteAddress) == nil)
            if pairingBusy {
                ProgressView().controlSize(.small)
                Button("取消配對") { app.cancelQuickPair() }
            } else if !app.expectedFingerprint.isEmpty {
                Button("返回已配對電腦") { showPairing = false }
            }
        }
        if app.pairingPhase != "idle" { Text(app.pairingMessage).font(.callout).textSelection(.enabled) }
    }

    @ViewBuilder private var pairedDevices: some View {
        let devices = app.discoveredWindows.filter { $0.fingerprint == app.expectedFingerprint }
        Text("尋找已配對的 Windows").font(.subheadline).bold()
        if devices.isEmpty {
            HStack {
                ProgressView().controlSize(.small)
                Text("正在等待已記住的 Windows。請在 Windows 啟動共享。").font(.callout)
            }
        }
        ForEach(devices) { device in
            HStack {
                Label(device.name, systemImage: "laptopcomputer")
                Spacer()
                Button("選擇並連線") {
                    app.chooseDiscovered(device)
                    app.connect()
                    showDevices = false
                }
            }
        }
        HStack {
            Button("再次尋找") { app.findWindows() }
            Button("手動設定連線位址", action: openSettings)
            Spacer()
            Button("收起") { showDevices = false }
        }
        Hint("探索結果只用來尋找位址，連線仍會核對已配對的身分。")
    }
}

private struct SetupStepRow: View {
    let step: WorkspacePresentation.Step
    var body: some View {
        HStack(spacing: 8) {
            icon.frame(width: 18)
            Text(step.title).fontWeight(step.state == .current ? .semibold : .regular)
                .foregroundStyle(step.state == .pending ? Color.secondary : Color.primary)
            Spacer()
            Text(label).font(.caption).foregroundStyle(.secondary)
        }
        .accessibilityElement(children: .ignore)
        .accessibilityLabel("\(step.title)：\(label)")
    }
    @ViewBuilder private var icon: some View {
        switch step.state {
        case .done: Image(systemName: "checkmark.circle.fill").foregroundStyle(.green)
        case .busy: ProgressView().controlSize(.small)
        case .current: Image(systemName: "arrow.right.circle.fill").foregroundStyle(Color.accentColor)
        case .pending: Image(systemName: "circle").foregroundStyle(.secondary)
        }
    }
    private var label: String {
        switch step.state {
        case .done: return "完成"
        case .busy: return "進行中"
        case .current: return "下一步"
        case .pending: return "待完成"
        }
    }
}
