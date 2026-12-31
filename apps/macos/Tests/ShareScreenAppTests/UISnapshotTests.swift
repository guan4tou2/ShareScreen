import AppKit
import SwiftUI
import XCTest

@testable import ShareScreenApp

/// Renders each sidebar tab to PNG for the Mac/Windows comparison in docs/UI_GUIDELINES.md.
/// Skipped unless SHARESCREEN_UI_SNAPSHOT_DIR names an output folder:
/// `SHARESCREEN_UI_SNAPSHOT_DIR=/path swift test --filter UISnapshotTests`.
final class UISnapshotTests: XCTestCase {
    @MainActor func testRenderEveryTab() throws {
        guard let out = ProcessInfo.processInfo.environment["SHARESCREEN_UI_SNAPSHOT_DIR"] else {
            throw XCTSkip("Set SHARESCREEN_UI_SNAPSHOT_DIR to write the snapshots")
        }
        try FileManager.default.createDirectory(atPath: out, withIntermediateDirectories: true)
        let dir = FileManager.default.temporaryDirectory.appendingPathComponent(UUID().uuidString)
        defer { try? FileManager.default.removeItem(at: dir) }
        // Home and Screens in the whole window at its default size; Settings at its full height.
        let tabs: [(String, CGFloat?)] = [("home", 780), ("displays", 780), ("settings", nil)]
        for (appearance, name) in [(NSAppearance.Name.darkAqua, "dark"), (.aqua, "light")] {
            for (tab, height) in tabs {
                setenv("SHARESCREEN_UI_TAB", tab, 1)
                let app = AppState(store: ConfigStore(directory: dir.path), demoProvider: { "{}" })
                let page = Self.page(tab, app: app).frame(width: 1000)
                let fitted = NSHostingView(rootView: page.fixedSize(horizontal: false, vertical: true)).fittingSize
                let size = NSRect(x: 0, y: 0, width: 1000, height: height ?? fitted.height)
                let host = NSHostingView(rootView: page.frame(height: size.height))
                let window = NSWindow(contentRect: size, styleMask: [.borderless], backing: .buffered, defer: false)
                window.appearance = NSAppearance(named: appearance)
                window.contentView = host
                for _ in 0..<10 {
                    RunLoop.main.run(until: Date().addingTimeInterval(0.1))
                    host.layoutSubtreeIfNeeded()
                }
                let rep = try XCTUnwrap(host.bitmapImageRepForCachingDisplay(in: host.bounds))
                host.cacheDisplay(in: host.bounds, to: rep)
                let png = try XCTUnwrap(rep.representation(using: .png, properties: [:]))
                try png.write(to: URL(fileURLWithPath: out).appendingPathComponent("mac-\(name)-\(tab).png"))
            }
        }
        unsetenv("SHARESCREEN_UI_TAB")
    }

    /// Settings scrolls, and an offscreen ScrollView does not render from the top, so its
    /// column is drawn without the window around it.
    @MainActor private static func page(_ tab: String, app: AppState) -> AnyView {
        guard tab == "settings" else { return AnyView(WorkspaceView(app: app).modifier(WorkspaceTheme())) }
        return AnyView(
            VStack(alignment: .leading, spacing: WorkspaceUI.sectionGap) {
                PageTitle(WorkspaceUI.settings) { EmptyView() }
                SettingsTab(app: app)
                PageTitle(WorkspaceUI.diagnostics) { EmptyView() }.padding(.top, WorkspaceUI.sectionGap)
                AdvancedTab(app: app, pairAnother: {}) {}
            }.padding(20).modifier(WorkspaceTheme()))
    }
}
