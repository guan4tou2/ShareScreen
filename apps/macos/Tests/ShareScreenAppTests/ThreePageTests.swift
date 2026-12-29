import AppKit
import SwiftUI
import XCTest

@testable import ShareScreenApp

/// Task 4.2: three tabs, a folding setup wizard and plain choices.
final class ThreePageTests: XCTestCase {
    func testSidebarHasThreeTabs() {
        XCTAssertEqual(WorkspaceSidebar.items.map(\.0), [.workspace, .displays, .settings])
    }
    func testReconnectPolicyMapsBothSwitches() {
        XCTAssertEqual(ReconnectPolicy(automatic: false, resume: true), .manual)
        XCTAssertEqual(ReconnectPolicy(automatic: true, resume: false), .reconnect)
        XCTAssertEqual(ReconnectPolicy(automatic: true, resume: true), .resume)
        XCTAssertEqual(ReconnectPolicy.allCases.count, 3)
    }
    func testQualityPresetsRoundTrip() {
        var profile = StreamProfile()
        for preset in QualityPreset.allCases {
            profile = preset.applied(to: profile)
            XCTAssertEqual(QualityPreset.matching(profile), preset)
            XCTAssertFalse(preset.title.contains("·"))
        }
        XCTAssertEqual(QualityPreset.sharp.applied(to: StreamProfile()).hiDPI, true)
        profile.height = 2160
        XCTAssertNil(QualityPreset.matching(profile), "4K shows as custom")
    }
    func testSetupFoldsFinishedSteps() {
        typealias Step = WorkspacePresentation.Step
        let steps = [
            Step(kind: .pair, title: "配對", state: .done), Step(kind: .connect, title: "連線", state: .done),
            Step(kind: .arrange, title: "排列", state: .current),
            Step(kind: .permission, title: "權限", state: .pending),
        ]
        XCTAssertEqual(SetupProgress.doneSummary(steps), "已完成：配對、連線")
        XCTAssertEqual(SetupProgress.pendingSummary(steps), "之後還有 1 步")
        XCTAssertNil(SetupProgress.doneSummary(Array(steps.suffix(2))))
        XCTAssertNil(SetupProgress.pendingSummary(Array(steps.prefix(3))))
    }
    func testSettingsAndDevicesFitTheContentWidth() throws {
        let dir = FileManager.default.temporaryDirectory.appendingPathComponent(UUID().uuidString)
        defer { try? FileManager.default.removeItem(at: dir) }
        let app = AppState(store: ConfigStore(directory: dir.path), demoProvider: { "{}" })
        for width: CGFloat in [620, 900] {
            let views: [AnyView] = [
                AnyView(SettingsTab(app: app)),
                AnyView(DevicesTab(app: app, host: app.hostReceiver, pair: {})),
                AnyView(FileTransferView(app: app)),
            ]
            for view in views {
                let host = NSHostingView(rootView: view.frame(width: width).modifier(WorkspaceTheme()))
                XCTAssertEqual(host.fittingSize.width, width, accuracy: 1)
            }
        }
    }
}
