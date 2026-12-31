import AppKit
import SwiftUI
import XCTest

@testable import ShareScreenApp

/// Renders key workspace states across Dark and Light appearances to PNG for visual review
/// and Mac/Windows comparison (docs/UI_GUIDELINES.md §10).
/// Skipped unless SHARESCREEN_UI_SNAPSHOT_DIR names an output folder:
/// `SHARESCREEN_UI_SNAPSHOT_DIR=/path swift test --filter UISnapshotTests`.
final class UISnapshotTests: XCTestCase {
    private struct Scenario {
        let name: String
        let tab: String
        let height: CGFloat?
        let fullColumn: Bool
        let expandDiagnostics: Bool
        let configure: @MainActor (AppState) -> Void
    }

    @MainActor func testRenderEveryTab() throws {
        guard let out = ProcessInfo.processInfo.environment["SHARESCREEN_UI_SNAPSHOT_DIR"] else {
            throw XCTSkip("Set SHARESCREEN_UI_SNAPSHOT_DIR to write the snapshots")
        }
        try FileManager.default.createDirectory(atPath: out, withIntermediateDirectories: true)
        let dir = FileManager.default.temporaryDirectory.appendingPathComponent(UUID().uuidString)
        defer { try? FileManager.default.removeItem(at: dir) }

        let scenarios = Self.scenarios()
        for (appearance, theme) in [(NSAppearance.Name.darkAqua, "dark"), (.aqua, "light")] {
            for scenario in scenarios {
                setenv("SHARESCREEN_UI_TAB", scenario.tab, 1)
                setenv("SHARESCREEN_UI_EXPAND_DIAGNOSTICS", scenario.expandDiagnostics ? "1" : "0", 1)
                let app = Self.makeApp(directory: dir.path)
                scenario.configure(app)
                let page = Self.page(scenario, app: app).frame(width: 1000)
                let fitted = NSHostingView(rootView: page.fixedSize(horizontal: false, vertical: true)).fittingSize
                let height = scenario.height ?? max(780, fitted.height)
                let size = NSRect(x: 0, y: 0, width: 1000, height: height)
                let host = NSHostingView(rootView: page.frame(height: size.height))
                let window = NSWindow(contentRect: size, styleMask: [.borderless], backing: .buffered, defer: false)
                window.appearance = NSAppearance(named: appearance)
                window.contentView = host
                for _ in 0..<6 {
                    RunLoop.main.run(until: Date().addingTimeInterval(0.03))
                    host.layoutSubtreeIfNeeded()
                }
                let rep = try XCTUnwrap(host.bitmapImageRepForCachingDisplay(in: host.bounds))
                host.cacheDisplay(in: host.bounds, to: rep)
                let png = try XCTUnwrap(rep.representation(using: .png, properties: [:]))
                try png.write(to: URL(fileURLWithPath: out).appendingPathComponent("mac-\(theme)-\(scenario.name).png"))
            }
        }
        unsetenv("SHARESCREEN_UI_TAB")
        unsetenv("SHARESCREEN_UI_EXPAND_DIAGNOSTICS")
    }

    @MainActor private static func makeApp(directory: String) -> AppState {
        let macBlock = AppState.Block(
            id: "cg-1-100", name: "MacBook Pro", x: 0, y: 0, width: 1512, height: 982, ppi: 200, dell: false)
        let native = NativeDisplay(
            block: macBlock, displayID: 1, bounds: CGRect(x: 0, y: 0, width: 1512, height: 982), stableID: "mac-builtin"
        )
        return AppState(
            store: ConfigStore(directory: directory),
            demoProvider: { "{}" },
            nativeDisplayProvider: { [native] }
        )
    }

    @MainActor private static func configurePaired(_ app: AppState) {
        app.expectedFingerprint = "AA:BB:CC:DD:EE:FF:00:11"
        app.peerDisplayName = "Workstation-Win11"
        app.peerPlatform = "windows"
        app.remoteAddress = "192.168.1.42:53001"
        app.accessibilityGranted = true
        app.screenCaptureGranted = true
        app.clipboardSync = true
        app.clipboardSupported = true
        app.videoSupported = true
        app.peerAppVersion = StreamProfile.release
    }

    @MainActor private static func configureConnectedArrangement(_ app: AppState) {
        configurePaired(app)
        app.connectionState = .connected
        app.connectionMessage = "已連線到 Workstation-Win11"
        app.demoMode = false
        let winPrimary = RemoteMonitor(
            id: "win-1", name: "Dell U2723QE", x: 0, y: 0, width: 3840, height: 2160, scale: 150,
            is_internal: false, connector: "DP", stable_id: "dell-u2723qe")
        let winSide = RemoteMonitor(
            id: "win-2", name: "ThinkPad 內建螢幕", x: 2560, y: 360, width: 1920, height: 1080, scale: 100,
            is_internal: true, connector: "eDP", stable_id: "win-builtin")
        app.remoteMonitors = [winPrimary, winSide]
        app.receiverMonitor = winPrimary.id
        app.blocks = [
            AppState.Block(
                id: "cg-1-100", name: "MacBook Pro", x: 0, y: 200, width: 1512, height: 982, ppi: 200, dell: false),
            AppState.Block(
                id: "win-1", name: "Dell U2723QE", x: 1512, y: 0, width: 2560, height: 1440, ppi: 150, dell: true),
            AppState.Block(
                id: "win-2", name: "ThinkPad 內建螢幕", x: 4072, y: 360, width: 1920, height: 1080, ppi: 100, dell: false),
        ]
        app.layout = LayoutState(baseline: "snapshot-ready", working: "snapshot-ready")
    }

    private static func scenarios() -> [Scenario] {
        [
            Scenario(name: "home", tab: "home", height: 780, fullColumn: false, expandDiagnostics: false) { _ in },
            Scenario(name: "home-pairing", tab: "home", height: 780, fullColumn: false, expandDiagnostics: false) {
                app in
                app.remoteAddress = "192.168.1.42:53001"
                app.pairingCode = "4829"
                app.discoveryMessage = "已找到 1 台裝置；選擇後輸入配對碼"
                app.discoveredWindows = [
                    DiscoveredWindows(
                        id: "workstation-win11", name: "Workstation-Win11", fingerprint: "AA:BB:CC:DD",
                        addresses: ["192.168.1.42:53001"], platform: "windows")
                ]
            },
            Scenario(name: "home-paired", tab: "home", height: 780, fullColumn: false, expandDiagnostics: false) {
                app in
                configurePaired(app)
                app.connectionState = .disconnected
                app.connectionMessage = "上次連線於 5 分鐘前"
            },
            Scenario(name: "home-controlling", tab: "home", height: 780, fullColumn: false, expandDiagnostics: false) {
                app in
                configureConnectedArrangement(app)
                app.controlling = true
                app.preferredMode = "windows"
            },
            Scenario(name: "home-extending", tab: "home", height: 780, fullColumn: false, expandDiagnostics: false) {
                app in
                configureConnectedArrangement(app)
                app.controlling = true
                app.preferredMode = "mac"
                app.videoPhase = .active
                app.videoMessage = "延伸桌面使用中（1440p 60 fps HEVC）"
            },
            Scenario(name: "home-issue", tab: "home", height: 780, fullColumn: false, expandDiagnostics: false) {
                app in
                configurePaired(app)
                app.connectionState = .disconnected
                app.connectionMessage = "handshake-timeout:tcp 192.168.1.42:53001"
            },
            Scenario(name: "displays", tab: "displays", height: 780, fullColumn: false, expandDiagnostics: false) {
                _ in
            },
            Scenario(
                name: "displays-arranged", tab: "displays", height: 780, fullColumn: false, expandDiagnostics: false
            ) { app in
                configureConnectedArrangement(app)
            },
            Scenario(name: "settings", tab: "settings", height: nil, fullColumn: true, expandDiagnostics: false) {
                app in
                configurePaired(app)
            },
            Scenario(
                name: "settings-diagnostics", tab: "settings", height: nil, fullColumn: true, expandDiagnostics: true
            ) { app in
                configureConnectedArrangement(app)
                app.screenCaptureGranted = false
            },
        ]
    }

    /// Full-column rendering for scrollable Settings states so every card is captured without clipping.
    @MainActor private static func page(_ scenario: Scenario, app: AppState) -> AnyView {
        guard scenario.fullColumn else {
            return AnyView(WorkspaceView(app: app).modifier(WorkspaceTheme()))
        }
        return AnyView(
            VStack(alignment: .leading, spacing: WorkspaceUI.sectionGap) {
                PageTitle(WorkspaceUI.settings) { EmptyView() }
                SettingsTab(app: app)
                if scenario.expandDiagnostics {
                    PageTitle(WorkspaceUI.diagnostics) { EmptyView() }.padding(.top, WorkspaceUI.sectionGap)
                    AdvancedTab(app: app, pairAnother: {}) {}
                } else {
                    SettingsExpanderCard(
                        WorkspaceUI.diagnostics, icon: WorkspaceUI.iconDiagnostics,
                        summary: app.workspacePresentation.badge, expanded: .constant(false)
                    ) { EmptyView() }
                }
            }.padding(20).modifier(WorkspaceTheme()))
    }
}
