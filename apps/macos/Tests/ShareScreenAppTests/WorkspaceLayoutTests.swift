import AppKit
import SwiftUI
import XCTest

@testable import ShareScreenApp

final class WorkspaceLayoutTests: XCTestCase {
    @MainActor
    func testSessionCardFitsCompactAndWideWindows() async throws {
        _ = NSApplication.shared
        let dir = FileManager.default.temporaryDirectory.appendingPathComponent(UUID().uuidString)
        defer { try? FileManager.default.removeItem(at: dir) }
        let app = AppState(store: ConfigStore(directory: dir.path), demoProvider: { "{}" })
        app.peerAppVersion = "0.14.7-dev"
        app.connectionState = .connected
        app.expectedFingerprint = String(repeating: "a", count: 64)
        app.videoSupported = true
        app.sessionRoles = SessionRoles(
            send_input: true, receive_input: false, send_video: true, receive_video: false, text: true)
        app.controlling = true
        app.accessibilityGranted = true
        app.screenCaptureGranted = true
        app.remoteMonitors = [
            RemoteMonitor(id: "test", name: "外接顯示器", x: 0, y: 0, width: 1920, height: 1080, scale: 100)
        ]
        app.receiverMonitor = "test"
        for phase in [VideoPhase.off, .preparing, .active, .error] {
            app.videoPhase = phase
            app.windowsDeskRequest = phase == .off
            app.deskStatus = phase == .active ? "雙向鍵鼠已就緒，從 Windows 藍邊進入" : nil
            for width: CGFloat in [570, 900] {
                let card = SessionCard(app: app, performNextStep: {}, openArrangement: {})
                let view = NSHostingView(rootView: card.frame(width: width))
                let size = view.fittingSize
                XCTAssertEqual(size.width, width, accuracy: 1)
                XCTAssertGreaterThan(size.height, 150)
                XCTAssertLessThan(size.height, 1200)
                view.setFrameSize(size)
                view.layoutSubtreeIfNeeded()
                XCTAssertFalse(view.hasAmbiguousLayout)
            }
        }
    }
}

extension WorkspaceLayoutTests {
    func testWindowsFrameSizeAndFormat() throws {
        func jpeg(_ width: Int) throws -> Data {
            let bitmap = try XCTUnwrap(
                NSBitmapImageRep(
                    bitmapDataPlanes: nil, pixelsWide: width, pixelsHigh: 1080, bitsPerSample: 8, samplesPerPixel: 3,
                    hasAlpha: false, isPlanar: false, colorSpaceName: .deviceRGB, bytesPerRow: 0, bitsPerPixel: 0))
            return try XCTUnwrap(bitmap.representation(using: .jpeg, properties: [:]))
        }
        XCTAssertNotNil(WindowsViewer.decode(try jpeg(1920)))
        XCTAssertNil(WindowsViewer.decode(try jpeg(1280)))
        XCTAssertNil(WindowsViewer.decode(Data([255, 216, 255, 217])))
    }
}

extension WorkspaceLayoutTests {
    @MainActor
    func testHomeChromeFitsCompactAndWideWindows() async {
        _ = NSApplication.shared
        let dir = FileManager.default.temporaryDirectory.appendingPathComponent(UUID().uuidString)
        defer { try? FileManager.default.removeItem(at: dir) }
        let app = AppState(store: ConfigStore(directory: dir.path), demoProvider: { "{}" })
        let models: [ConnectionModel] = [
            .controller(
                peerName: "", peerPlatform: nil, paired: false, pairing: false, connection: .disconnected,
                controlling: false, address: "", rtt: nil),
            .controller(
                peerName: "辦公室 Windows 桌機", peerPlatform: "windows", paired: true, pairing: false,
                connection: .connected, controlling: true, address: "169.254.27.166", rtt: 0.8),
            .receiver(phase: "waiting", requester: "", code: "481207"),
        ]
        for receiving in [false, true] {
            app.receiverVisible = receiving
            for (index, model) in models.enumerated() {
                for width: CGFloat in [620, 900] {
                    let content = HStack(spacing: 8) {
                        WorkspaceSidebar(tab: .constant(.workspace))
                        VStack(spacing: 16) {
                            WorkspaceToolbar(status: "已連線", tone: .ready, stopLabel: "停止控制", stop: {}, openStatus: {})
                            HStack {
                                WorkspaceRoleSwitch(app: app, host: app.hostReceiver)
                                Spacer()
                                StageRow(
                                    stages: StageProgress.controller(paired: true, connected: true, controlling: false))
                            }
                            ConnectionDiagram(model: model)
                        }
                    }.frame(width: width + 220).padding(8).modifier(WorkspaceTheme())
                    let view = NSHostingView(rootView: content)
                    XCTAssertEqual(view.fittingSize.width, width + 236, accuracy: 1)
                    XCTAssertLessThan(view.fittingSize.height, 520)
                    if width == 900, !receiving,
                        let destination = ProcessInfo.processInfo.environment["SHARESCREEN_QA_PREVIEWS"]
                    {
                        view.frame.size = CGSize(width: view.fittingSize.width, height: 420)
                        view.layoutSubtreeIfNeeded()
                        if let bitmap = view.bitmapImageRepForCachingDisplay(in: view.bounds) {
                            view.cacheDisplay(in: view.bounds, to: bitmap)
                            try? bitmap.representation(using: .png, properties: [:])?.write(
                                to: URL(fileURLWithPath: destination).appendingPathComponent("home-\(index).png"))
                        }
                    }
                }
            }
        }
    }
}

extension WorkspaceLayoutTests {
    @MainActor
    func testWorkspaceSections() async {
        _ = NSApplication.shared
        let dir = FileManager.default.temporaryDirectory.appendingPathComponent(UUID().uuidString)
        defer { try? FileManager.default.removeItem(at: dir) }
        let app = AppState(store: ConfigStore(directory: dir.path), demoProvider: { "{}" })
        for i in 3..<7 {
            for width: CGFloat in [590, 900] {
                let content = VStack {
                    if i < 4 {
                        SettingsTab(app: app)
                    } else {
                        AdvancedTab(app: app, pairAnother: {}, openStatus: {}, section: i - 4)
                    }
                }.frame(width: width).padding(20).modifier(WorkspaceTheme()).environment(\.colorScheme, .dark)
                let view = NSHostingView(rootView: content)
                let size = view.fittingSize
                XCTAssertEqual(size.width, width + 40, accuracy: 1)
                XCTAssertGreaterThan(size.height, 140)
                if width == 590, let destination = ProcessInfo.processInfo.environment["SHARESCREEN_QA_PREVIEWS"] {
                    view.frame.size = size
                    view.layoutSubtreeIfNeeded()
                    if let bitmap = view.bitmapImageRepForCachingDisplay(in: view.bounds) {
                        view.cacheDisplay(in: view.bounds, to: bitmap)
                        try? bitmap.representation(using: .png, properties: [:])?.write(
                            to: URL(fileURLWithPath: destination).appendingPathComponent("section-\(i).png"))
                    }
                }
            }
        }
    }
}
