import AppKit
import SwiftUI

/// Menu bar menu: status first, then the one action that matters now, then mode,
/// speed and windows. Every item does what its title says.
struct MenuBarView: View {
    @ObservedObject var app: AppState
    @Environment(\.openWindow) private var openWindow

    var body: some View {
        let presentation = app.workspacePresentation
        let readiness = app.setupReadiness
        Text(presentation.headline)
        if !app.reverseRequested && !app.textSession && app.workspaceIssue == nil, !app.controlling {
            Text(readiness.explanation).font(.caption)
        }
        Divider()
        if !app.reverseRequested && !app.textSession {
            switch readiness.step {
            case .ready:
                Button("開始鍵鼠控制") { app.startControl() }
            case .controlling:
                Button("停止鍵鼠控制（Ctrl＋Option＋Escape）") { app.stopControl() }
            case .connect:
                Button(readiness.button) { app.connect() }
            default:
                Button(readiness.button) { show("connection") }.disabled(readiness.busy)
            }
        }
        if app.connectionState != "disconnected" {
            Button("中斷連線") { app.disconnect() }
        }
        Divider()
        if !app.reverseRequested && !app.textSession {
            Toggle(
                "Windows 模式",
                isOn: Binding(
                    get: { app.videoPhase != "active" && !app.switchingMode },
                    set: { if $0 { app.chooseWindowsMode() } })
            ).disabled(app.switchingMode || app.connectionState != "connected")
            Toggle(
                "Mac 延伸模式",
                isOn: Binding(
                    get: { app.videoPhase == "active" },
                    set: { enabled in
                        if enabled { startMacMode() } else { app.chooseWindowsMode() }
                    })
            ).disabled(app.switchingMode || app.connectionState != "connected")
            Menu("游標與捲動速度") {
                ForEach(SpeedPreset.allCases) { preset in
                    Button(preset.rawValue) { app.applySpeedPreset(preset) }
                }
            }
            Divider()
        }
        Button("開啟工作區") { show("connection") }
        Button("排列螢幕") { show("arrange") }
        Button("連線詳情") { show("connection-status") }
        Divider()
        Button("檢查更新…") { ReleaseCheck.start() }
        Button("結束 ShareScreen") {
            app.disconnect()
            NSApplication.shared.terminate(nil)
        }
    }

    /// Starts Mac mode when everything it needs is ready; otherwise opens the
    /// workspace, where the missing piece is explained.
    private func startMacMode() {
        let ready =
            app.macModeTargetReady && app.accessibilityGranted && app.screenCaptureGranted
            && ["off", "error"].contains(app.videoPhase)
        if ready { app.startMacMode() } else { show("connection") }
    }

    private func show(_ window: String) {
        openWindow(id: window)
        NSApplication.shared.activate(ignoringOtherApps: true)
    }
}

/// Menu bar icon that reflects the current state and opens the workspace on launch.
struct MenuBarLabel: View {
    @ObservedObject var app: AppState
    @Environment(\.openWindow) private var openWindow
    @State private var opened = false

    var body: some View {
        Image(systemName: app.workspacePresentation.menuSymbol)
            .accessibilityLabel("ShareScreen：\(app.workspacePresentation.headline)")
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

@_silgen_name("ss_check_updates")
private func ss_check_updates() -> UnsafeMutablePointer<CChar>?

@MainActor
private enum ReleaseCheck {
    static var running = false

    static func start() {
        guard !running else { return }
        running = true
        Task {
            let result = await Task.detached {
                guard let pointer = ss_check_updates() else { return "無法取得版本資訊。" }
                defer { ss_session_string_free(pointer) }
                return String(cString: pointer)
            }.value
            running = false
            let alert = NSAlert()
            let version = Bundle.main.object(forInfoDictionaryKey: "CFBundleVersion") as? String ?? ""
            alert.messageText = "ShareScreen " + version
            alert.informativeText = result
            alert.addButton(withTitle: "關閉")
            alert.addButton(withTitle: "查看下載頁")
            NSApp.activate(ignoringOtherApps: true)
            if alert.runModal() == .alertSecondButtonReturn,
                let url = URL(string: "https://github.com/guan4tou2/ShareScreen/releases")
            {
                NSWorkspace.shared.open(url)
            }
        }
    }
}
