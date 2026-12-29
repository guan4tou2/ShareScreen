import AppKit
import ShareScreenFFI
import SwiftUI

/// Menu bar menu: status first, then the one action that matters now, then mode,
/// speed and windows. Every item does what its title says.
struct MenuBarView: View {
    @ObservedObject var app: AppState
    @ObservedObject private var host: ReceiverState
    init(app: AppState) {
        self.app = app
        self.host = app.hostReceiver
    }
    @Environment(\.openWindow) private var openWindow

    @State private var dropTargeted = false
    @State private var fileNotice = ""

    /// A 300 pt popover (0.15): status and the one action that matters, mode, clipboard and
    /// speed, a drop zone for files, then the windows.
    var body: some View {
        let presentation = app.workspacePresentation
        let readiness = app.setupReadiness
        VStack(alignment: .leading, spacing: 12) {
            if let status = host.menuStatus {
                Label(status, systemImage: "display").font(.headline)
                Button("停止共享") { host.stop() }
            } else {
                HStack(spacing: 8) {
                    Circle().fill(presentation.tone.color).frame(width: 8, height: 8).accessibilityHidden(true)
                    Text(app.peerDisplayName.isEmpty ? "ShareScreen" : app.peerDisplayName)
                        .font(.headline).lineLimit(1)
                    Spacer()
                }
                Text(presentation.headline).font(.caption).foregroundStyle(.secondary).lineLimit(2)
                if !app.peerClipboardOnly { primaryAction(readiness) }
                if !app.peerClipboardOnly && app.connectionState == .connected {
                    Picker(
                        "顯示模式",
                        selection: Binding(
                            get: { app.videoPhase == .active ? DisplayChoice.extend : .separate },
                            set: { choice in
                                if choice == .extend { startMacMode() } else { app.chooseWindowsMode() }
                            })
                    ) {
                        Text(WorkspaceUI.windowsMode).tag(DisplayChoice.separate)
                        Text(WorkspaceUI.macMode).tag(DisplayChoice.extend)
                    }
                    .pickerStyle(.segmented).labelsHidden()
                    .disabled(app.switchingMode)
                    .help(macModeReady ? WorkspaceUI.macHint : "延伸桌面需先完成設定")
                }
                Toggle("共用剪貼簿", isOn: $app.clipboardSync)
                    .onChange(of: app.clipboardSync) { _ in app.updateClipboardSync() }
                if !app.peerClipboardOnly {
                    Picker(
                        "速度",
                        selection: Binding(
                            get: { SpeedPreset.matching(pointer: app.pointerGain, scroll: app.scrollGain) },
                            set: { if let preset = $0 { app.applySpeedPreset(preset) } })
                    ) {
                        ForEach(SpeedPreset.allCases) { Text($0.rawValue).tag(Optional($0)) }
                    }.pickerStyle(.segmented)
                }
                if app.connectionState == .connected && app.clipboardSync { dropZone }
            }
            Divider()
            HStack {
                Button("開啟工作區") { show("connection") }
                Button("排列螢幕") {
                    app.requestedTab = .displays
                    show("connection")
                }
                Spacer()
                Menu {
                    Button("連線詳情") { show("connection-status") }
                    Button(WorkspaceUI.checkUpdates) { ReleasePage.open() }
                    Divider()
                    Button(WorkspaceUI.quitApp) {
                        app.disconnect()
                        NSApplication.shared.terminate(nil)
                    }
                } label: {
                    Image(systemName: "ellipsis.circle")
                }.menuStyle(.borderlessButton).fixedSize().accessibilityLabel("更多")
            }
        }
        .padding(14)
        .frame(width: 300)
    }

    @ViewBuilder private func primaryAction(_ readiness: SetupReadiness) -> some View {
        HStack {
            switch readiness.step {
            case .ready:
                Button("開始鍵鼠控制") { app.startControl() }.buttonStyle(.borderedProminent)
            case .controlling:
                Button("停止鍵鼠控制") { app.stopControl() }.buttonStyle(.borderedProminent)
                    .help("Ctrl＋Option＋Escape 隨時停止；Ctrl＋Option＋L 鎖定游標所在電腦")
            case .connect:
                Button(readiness.button) { app.connectAndControl() }.buttonStyle(.borderedProminent)
            default:
                Button(readiness.button) { show("connection") }.disabled(readiness.busy)
            }
            Spacer()
            if app.connectionState != .disconnected {
                Button("中斷連線") { app.disconnect() }
            }
        }
    }

    /// Drop one file to send it to the connected computer.
    private var dropZone: some View {
        VStack(spacing: 4) {
            Label("拖入檔案傳送", systemImage: "arrow.down.doc").font(.callout)
            if let progress = app.fileQueue.progressLabel {
                Text(progress).font(.caption).monospacedDigit()
            } else if !fileNotice.isEmpty {
                Text(fileNotice).font(.caption).foregroundStyle(.secondary).lineLimit(2)
            }
        }
        .frame(maxWidth: .infinity).padding(.vertical, 12)
        .background(
            RoundedRectangle(cornerRadius: WorkspaceUI.radiusControl)
                .strokeBorder(
                    dropTargeted ? Color.accentColor : Color.secondary.opacity(0.4),
                    style: StrokeStyle(lineWidth: dropTargeted ? 2 : 1, dash: [5]))
        )
        .dropDestination(for: URL.self) { items, _ in
            guard items.count == 1, let url = items.first, url.isFileURL else { return false }
            fileNotice = app.session.sendFile(url) ?? "已排入傳送"
            return true
        } isTargeted: {
            dropTargeted = $0
        }
        .accessibilityElement(children: .combine)
        .accessibilityHint("把一個檔案拖到這裡，傳給目前連線的電腦")
    }

    /// Starts Mac mode when everything it needs is ready; otherwise opens the
    /// workspace, where the missing piece is explained.
    private enum DisplayChoice: Hashable { case separate, extend }

    private var macModeReady: Bool {
        app.macModeTargetReady && app.accessibilityGranted && app.screenCaptureGranted
    }

    private func startMacMode() {
        if macModeReady && app.videoPhase.isIdle { app.startMacMode() } else { show("connection") }
    }

    private func show(_ window: String) {
        openWindow(id: window)
        NSApplication.shared.activate(ignoringOtherApps: true)
    }
}

/// Menu bar icon that reflects the current state and opens the workspace on launch.
struct MenuBarLabel: View {
    @ObservedObject var app: AppState
    @ObservedObject private var host: ReceiverState
    init(app: AppState) {
        self.app = app
        self.host = app.hostReceiver
    }
    @Environment(\.openWindow) private var openWindow
    @State private var opened = false

    var body: some View {
        Image(systemName: host.menuStatus == nil ? app.workspacePresentation.menuSymbol : "display")
            .accessibilityLabel("ShareScreen：\(host.menuStatus ?? app.workspacePresentation.headline)")
            .onAppear {
                guard !opened else { return }
                opened = true
                showWorkspace()
            }
            .onReceive(NotificationCenter.default.publisher(for: .shareScreenReopen)) { _ in showWorkspace() }
    }

    private func showWorkspace() {
        openWindow(id: "connection")
        NSApplication.shared.activate(ignoringOtherApps: true)
    }
}

extension Notification.Name {
    static let shareScreenReopen = Notification.Name("ShareScreen.reopenConnection")
}

/// Opens the release page in the browser. Downloading and installing stay with the person.
enum ReleasePage {
    static func open() {
        if let url = URL(string: "https://github.com/guan4tou2/ShareScreen/releases") { NSWorkspace.shared.open(url) }
    }
}
