// ShareScreen macOS menu bar controller: M2 authenticated Windows input and arrangement.
// Mac virtual display streaming is reserved for M3.

import ShareScreenFFI
import SwiftUI

// ─── FFI ─────────────────────────────────────────────────────────────

// ─── 排列視窗（F12） ────────────────────────────────────────────────

struct AlertItem: Identifiable {
    let msg: String
    var id: String { msg }
}

// ─── 主 App ─────────────────────────────────────────────────────────

@main
struct ShareScreenApp: App {
    @NSApplicationDelegateAdaptor(AppDelegate.self) var delegate
    @StateObject private var app: AppState = AppState()

    var body: some Scene {
        Window(WorkspaceUI.workspaceTitle, id: "connection") { WorkspaceView(app: app).modifier(WorkspaceTheme()) }
            .defaultSize(width: 980, height: 720)
            .commands {
                CommandMenu("控制") {
                    Button(app.remoteStopLabel ?? "停止控制") { app.stopRemoteActivity() }
                        .disabled(app.remoteStopLabel == nil)
                    Button("中斷連線") { app.disconnect() }
                        .keyboardShortcut("d", modifiers: [.command, .shift])
                        .disabled(app.connectionState == .disconnected)
                }
            }
        MenuBarExtra {
            MenuBarView(app: app)
        } label: {
            MenuBarLabel(app: app)
        }
        .menuBarExtraStyle(.window)
        Window(WorkspaceUI.details, id: "connection-status") {
            ConnectionStatusView(app: app).modifier(WorkspaceTheme())
        }
        .defaultSize(width: 780, height: 720)
    }

}

final class AppDelegate: NSObject, NSApplicationDelegate {
    func applicationDidFinishLaunching(_ notification: Notification) {
        NSApplication.shared.activate(ignoringOtherApps: true)
    }

    func applicationShouldHandleReopen(_ sender: NSApplication, hasVisibleWindows flag: Bool) -> Bool {
        NotificationCenter.default.post(name: .shareScreenReopen, object: nil)
        return true
    }
}
