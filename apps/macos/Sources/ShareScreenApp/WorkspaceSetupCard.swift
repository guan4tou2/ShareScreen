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
    private var pairingBusy: Bool { app.pairingPhase.isBusy }
    /// A wrong code clears the field and puts the cursor back in it (docs/UI_GUIDELINES.md 4).
    @FocusState private var codeFocused: Bool

    var body: some View {
        DashboardCard {
            HStack {
                Text("開始使用").font(.headline)
                Spacer()
                Label(peerName, systemImage: "laptopcomputer").font(.callout).foregroundStyle(.secondary)
            }
            // Finished steps fold into one line; only the step in progress is spelled out.
            VStack(alignment: .leading, spacing: 8) {
                if let done = SetupProgress.doneSummary(presentation.steps) {
                    Label(done, systemImage: "checkmark.circle.fill").foregroundStyle(WorkspacePalette.ok)
                        .font(.callout)
                }
                ForEach(presentation.steps.filter { $0.state == .current || $0.state == .busy }) { step in
                    SetupStepRow(step: step)
                }
                if let left = SetupProgress.pendingSummary(presentation.steps) { Hint(left) }
            }
            if !presentation.setupComplete && !(readiness.step == .pair && pairingVisible) {
                Divider()
                Text(readiness.explanation).fixedSize(horizontal: false, vertical: true)
                HStack {
                    Button(readiness.button, action: performNextStep)
                        .buttonStyle(WorkspaceButtonStyle(.primary)).keyboardShortcut(.defaultAction)
                        .disabled(readiness.busy)
                    if app.connectionState != .disconnected {
                        Button("中斷連線") { app.disconnect() }
                    }
                    if !app.expectedFingerprint.isEmpty && app.connectionState != .connected && !readiness.busy {
                        Button("重新尋找裝置") {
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
        return app.expectedFingerprint.isEmpty ? "尚未選擇裝置" : "已配對的裝置"
    }

    private var hasAddress: Bool { PairingBridge.endpoints(app.remoteAddress) != nil }

    @ViewBuilder private var pairingForm: some View {
        let current = PairingGuide.current(hasAddress: hasAddress, phase: app.pairingPhase)
        Text("配對新的裝置").font(.subheadline).bold()
        VStack(alignment: .leading, spacing: 6) {
            ForEach(PairingGuide.Step.allCases) { step in
                PairingStepRow(step: step, current: current)
            }
        }
        .onAppear {
            // Opening the form is the request to look for devices.
            if app.discoveredWindows.isEmpty && !pairingBusy { app.findWindows() }
        }
        .onChange(of: app.discoveredWindows) { devices in
            if let only = PairingGuide.onlyChoice(devices, hasAddress: hasAddress) { app.chooseDiscovered(only) }
            submitIfReady()
        }
        HStack {
            Button(app.discoveredWindows.isEmpty ? WorkspaceUI.findDevice : "重新尋找") { app.findWindows() }
                .disabled(pairingBusy)
            Hint(app.discoveryMessage)
        }
        ForEach(app.discoveredWindows) { device in
            HStack {
                Label(device.name, systemImage: "laptopcomputer")
                if let platform = device.platform {
                    Text(PeerName.platformName(platform)).font(.caption).foregroundStyle(.secondary)
                }
                Spacer()
                if device.preferredAddress(local: app.localNetwork) == app.remoteAddress {
                    Text("已選擇").font(.caption).foregroundStyle(.secondary)
                } else {
                    Button("選擇") {
                        app.chooseDiscovered(device)
                        submitIfReady()
                    }.disabled(pairingBusy)
                }
            }
        }
        DisclosureGroup(WorkspaceUI.manualAddress) {
            TextField(WorkspaceUI.peerAddress, text: $app.remoteAddress).disabled(pairingBusy)
                .onSubmit(submitIfReady)
            Hint("位址顯示在對方的「連線詳情」。")
        }
        VStack(alignment: .leading, spacing: 10) {
            PairingCodeSlots(code: app.pairingCode)
            HStack {
                TextField(WorkspaceUI.sixDigitCode, text: $app.pairingCode)
                    .font(.system(.title3, design: .monospaced)).frame(maxWidth: 160).disabled(pairingBusy)
                    .focused($codeFocused)
                    .onChange(of: app.pairingPhase) { phase in
                        if phase == .failed {
                            app.pairingCode = ""
                            codeFocused = true
                        }
                    }
                    .onChange(of: app.pairingCode) { value in
                        let digits = String(value.filter { $0.isASCII && $0.isNumber }.prefix(6))
                        if digits != value { app.pairingCode = digits } else { submitIfReady() }
                    }
                    .accessibilityHint(WorkspaceUI.pairStepCodeHint)
                if pairingBusy {
                    ProgressView().controlSize(.small)
                    Button(WorkspaceUI.cancelPairing) { app.cancelQuickPair() }
                } else {
                    // Typing six digits starts pairing; the button stays for keyboard users.
                    Button(WorkspaceUI.pairDevice) { app.beginQuickPair() }
                        .buttonStyle(WorkspaceButtonStyle(.primary))
                        .disabled(app.pairingCode.count != 6 || !hasAddress)
                    if !app.expectedFingerprint.isEmpty { Button("返回已配對電腦") { showPairing = false } }
                }
            }
        }
        if app.pairingPhase != .idle { Text(app.pairingMessage).font(.callout).textSelection(.enabled) }
    }

    private func submitIfReady() {
        if PairingGuide.submits(code: app.pairingCode, hasAddress: hasAddress, phase: app.pairingPhase) {
            app.beginQuickPair()
        }
    }

    @ViewBuilder private var pairedDevices: some View {
        let devices = app.discoveredWindows.filter { $0.fingerprint == app.expectedFingerprint }
        Text("尋找已配對的裝置").font(.subheadline).bold()
        if devices.isEmpty {
            HStack {
                ProgressView().controlSize(.small)
                Text("正在等待已記住的裝置。請在對方開始共享。").font(.callout)
            }
        }
        ForEach(devices) { device in
            HStack {
                Label(device.name, systemImage: "laptopcomputer")
                if let platform = device.platform {
                    Text(PeerName.platformName(platform)).font(.caption).foregroundStyle(.secondary)
                }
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
        Hint("連線仍會核對配對身分").help("探索結果只用來尋找位址，連線仍會核對已配對的身分。")
    }
}

/// One pairing step; the current one says what to do and on which computer.
private struct PairingStepRow: View {
    let step: PairingGuide.Step
    let current: PairingGuide.Step
    var body: some View {
        HStack(alignment: .firstTextBaseline, spacing: 8) {
            Image(systemName: icon).foregroundStyle(step == current ? WorkspacePalette.accent : .secondary)
                .frame(width: 18)
            VStack(alignment: .leading, spacing: 2) {
                Text("\(step.rawValue + 1). \(step.title)")
                    .fontWeight(step == current ? .semibold : .regular)
                    .foregroundStyle(step.rawValue > current.rawValue ? Color.secondary : Color.primary)
                if step == current { Text(step.detail).font(.caption).foregroundStyle(.secondary) }
            }
        }
        .accessibilityElement(children: .combine)
        .accessibilityAddTraits(step == current ? .isSelected : [])
    }
    private var icon: String {
        step.rawValue < current.rawValue
            ? "checkmark.circle.fill" : step == current ? "arrow.right.circle.fill" : "circle"
    }
}

/// The one-line summaries of the setup wizard.
enum SetupProgress {
    static func doneSummary(_ steps: [WorkspacePresentation.Step]) -> String? {
        let done = steps.filter { $0.state == .done }.map(\.title)
        return done.isEmpty ? nil : "已完成：" + done.joined(separator: "、")
    }
    static func pendingSummary(_ steps: [WorkspacePresentation.Step]) -> String? {
        let left = steps.filter { $0.state == .pending }.count
        return left == 0 ? nil : "之後還有 \(left) 步"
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
        case .done: Image(systemName: "checkmark.circle.fill").foregroundStyle(WorkspacePalette.ok)
        case .busy: ProgressView().controlSize(.small)
        case .current: Image(systemName: "arrow.right.circle.fill").foregroundStyle(WorkspacePalette.accent)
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

/// Six segmented slots (3 + 3) mirroring the pairing code as the user types.
private struct PairingCodeSlots: View {
    let code: String
    private var chars: [Character] { Array(code.prefix(6)) }

    var body: some View {
        HStack(spacing: 6) {
            ForEach(0..<6, id: \.self) { index in
                let digit = index < chars.count ? String(chars[index]) : ""
                let active = index == chars.count && chars.count < 6
                let filled = !digit.isEmpty
                Text(digit)
                    .font(.system(size: WorkspaceUI.fontTitle, design: .monospaced))
                    .foregroundStyle(WorkspacePalette.ink)
                    .frame(width: 32, height: 40)
                    .background(
                        RoundedRectangle(cornerRadius: WorkspaceUI.radiusControl)
                            .fill(filled ? WorkspacePalette.accentTint : WorkspacePalette.well)
                    )
                    .overlay(
                        RoundedRectangle(cornerRadius: WorkspaceUI.radiusControl)
                            .stroke(
                                active || filled ? WorkspacePalette.accent : WorkspacePalette.line,
                                lineWidth: active ? 2 : 1
                            )
                    )
                if index == 2 {
                    Spacer().frame(width: 4)
                }
            }
        }
        .accessibilityHidden(true)
    }
}
