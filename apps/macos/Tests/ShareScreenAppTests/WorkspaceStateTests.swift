import XCTest

@testable import ShareScreenApp

/// The state table is generated for both apps; these checks keep it usable.
final class WorkspaceStateTests: XCTestCase {
    func testEveryStateHasATitleAndAKnownAction() {
        let buttons: Set<String> = [
            WorkspaceUI.pairDevice, WorkspaceUI.cancelPairing, WorkspaceUI.startControl, WorkspaceUI.stopControl,
            WorkspaceUI.showCode, WorkspaceUI.allowDevice, WorkspaceUI.stopSharing, WorkspaceUI.findDevice,
            WorkspaceUI.retryConnection, WorkspaceUI.reenterCode, WorkspaceUI.retryNow, WorkspaceUI.openSettings,
        ]
        for state in WorkspaceUI.State.allCases {
            XCTAssertFalse(state.title.isEmpty, state.rawValue)
            if let action = state.action { XCTAssertTrue(buttons.contains(action), state.rawValue) }
        }
        XCTAssertNil(WorkspaceUI.State.searching.action)
    }

    func testTitlesAreDistinctAndUseNoMiddleDots() {
        let titles = WorkspaceUI.State.allCases.map(\.title)
        XCTAssertEqual(Set(titles).count, titles.count)
        XCTAssertFalse(titles.contains { $0.contains("·") })
    }

    func testPaletteKeepsReadableContrast() {
        func luminance(_ rgb: Int) -> Double {
            func channel(_ v: Int) -> Double {
                let c = Double(v) / 255
                return c <= 0.03928 ? c / 12.92 : pow((c + 0.055) / 1.055, 2.4)
            }
            return 0.2126 * channel(rgb >> 16) + 0.7152 * channel((rgb >> 8) & 255) + 0.0722 * channel(rgb & 255)
        }
        func ratio(_ a: Int, _ b: Int) -> Double {
            let (x, y) = (luminance(a), luminance(b))
            return (max(x, y) + 0.05) / (min(x, y) + 0.05)
        }
        typealias Theme = (
            window: Int, card: Int, well: Int, ink: Int, muted: Int, accentInk: Int, dangerInk: Int, accent: Int,
            danger: Int
        )
        let dark: Theme = (
            WorkspaceUI.colorWindow, WorkspaceUI.colorCard, WorkspaceUI.colorWell, WorkspaceUI.colorInk,
            WorkspaceUI.colorMuted, WorkspaceUI.colorAccentInk, WorkspaceUI.colorDangerInk, WorkspaceUI.colorAccent,
            WorkspaceUI.colorDanger
        )
        let light: Theme = (
            WorkspaceUI.colorWindowLight, WorkspaceUI.colorCardLight, WorkspaceUI.colorWellLight,
            WorkspaceUI.colorInkLight, WorkspaceUI.colorMutedLight, WorkspaceUI.colorAccentInkLight,
            WorkspaceUI.colorDangerInkLight, WorkspaceUI.colorAccentLight, WorkspaceUI.colorDangerLight
        )
        for theme in [dark, light] {
            for surface in [theme.window, theme.card, theme.well] {
                XCTAssertGreaterThanOrEqual(ratio(theme.ink, surface), 4.5)
                XCTAssertGreaterThanOrEqual(ratio(theme.muted, surface), 4.5)
                XCTAssertGreaterThanOrEqual(ratio(theme.accentInk, surface), 4.5)
                XCTAssertGreaterThanOrEqual(ratio(theme.dangerInk, surface), 4.5)
            }
            XCTAssertGreaterThanOrEqual(ratio(0xFFFFFF, theme.accent), 4.5)
            XCTAssertGreaterThanOrEqual(ratio(0xFFFFFF, theme.danger), 4.5)
        }
    }
}

final class ConnectionModelTests: XCTestCase {
    private func controller(
        name: String = "", paired: Bool = false, pairing: Bool = false, connection: ConnectionPhase = .disconnected,
        controlling: Bool = false, address: String = "", rtt: Double? = nil
    ) -> ConnectionModel {
        .controller(
            peerName: name, peerPlatform: name.isEmpty ? nil : "windows", paired: paired, pairing: pairing,
            connection: connection, controlling: controlling, address: address, rtt: rtt)
    }
    func testControllerLineFollowsTheSessionState() {
        XCTAssertEqual(controller().link, .none)
        XCTAssertNil(controller().peer)
        XCTAssertEqual(controller(paired: true).peer, "已配對的裝置")
        XCTAssertEqual(controller(name: "桌機", pairing: true).link, .waiting)
        XCTAssertEqual(controller(name: "桌機", connection: .connecting).link, .waiting)
        let connected = controller(name: "桌機", connection: .connected, address: "169.254.1.2", rtt: 0.4)
        XCTAssertEqual(connected.link, .connected)
        XCTAssertEqual(connected.label, "有線直連，往返 1 ms")
        XCTAssertEqual(connected.peerSystem, "Windows")
        XCTAssertEqual(
            controller(name: "桌機", connection: .connected, controlling: true, address: "10.0.0.2").label, "區域網路")
        XCTAssertEqual(controller(name: "桌機", connection: .connected, controlling: true).link, .active)
    }
    func testReceiverLineFollowsTheHostPhase() {
        XCTAssertEqual(ConnectionModel.receiver(phase: "idle", requester: "", code: "").link, .none)
        XCTAssertEqual(ConnectionModel.receiver(phase: "waiting", requester: "", code: "123456").label, "等待對方輸入配對碼")
        XCTAssertEqual(ConnectionModel.receiver(phase: "waiting", requester: "桌機", code: "").peer, "桌機")
        XCTAssertEqual(ConnectionModel.receiver(phase: "connected", requester: "", code: "").link, .active)
        XCTAssertEqual(
            ConnectionModel.receiver(phase: "connected", requester: "", code: "").label, WorkspaceUI.hostActive)
        XCTAssertEqual(
            ConnectionModel.receiver(phase: "connected", requester: "", code: "", controlling: true).label,
            WorkspaceUI.hostControlling)
    }
    func testStagesMarkOnlyOneCurrentStep() {
        let marks = StageProgress.controller(paired: true, connected: false, controlling: false).map(\.1)
        XCTAssertEqual(marks, [.done, .current, .pending])
        XCTAssertEqual(
            StageProgress.controller(paired: true, connected: true, controlling: true).map(\.1), [.done, .done, .done])
        XCTAssertEqual(StageProgress.receiver(phase: "idle", paired: false).map(\.1), [.current, .pending, .pending])
    }
}
