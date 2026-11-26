import XCTest

@testable import ShareScreenApp

final class WorkspacePresentationTests: XCTestCase {
    private func present(
        paired: Bool = true, pairing: Bool = false, connection: String = "connected", arranged: Bool = true,
        accessibility: Bool = true, controlling: Bool = false, video: String = "off", remote: Bool = false,
        issue: Bool = false
    ) -> WorkspacePresentation {
        WorkspacePresentation(
            readiness: SetupReadiness(
                paired: paired, pairing: pairing, connection: connection, arrangementReady: arranged,
                accessibility: accessibility, controlling: controlling, videoPhase: video),
            remoteOwnership: remote, hasIssue: issue)
    }

    func testFirstLaunchPointsAtPairingAndNothingElse() {
        let view = present(paired: false, connection: "disconnected", arranged: false, accessibility: false)
        XCTAssertEqual(view.headline, "尚未配對 Windows")
        XCTAssertEqual(view.tone, .neutral)
        XCTAssertFalse(view.setupComplete)
        XCTAssertEqual(view.steps.map(\.state), [.current, .pending, .pending, .pending])
    }

    func testExactlyOneStepIsCurrentOrBusyUntilSetupCompletes() {
        let cases = [
            present(paired: false, connection: "disconnected", arranged: false),
            present(paired: false, pairing: true, connection: "disconnected", arranged: false),
            present(connection: "disconnected", arranged: false),
            present(connection: "connecting", arranged: false),
            present(arranged: false),
            present(accessibility: false),
        ]
        for view in cases {
            XCTAssertFalse(view.setupComplete, view.headline)
            XCTAssertEqual(view.steps.filter { $0.state == .current || $0.state == .busy }.count, 1, view.headline)
        }
    }

    func testPermissionGrantedEarlyShowsDoneWithoutSkippingEarlierSteps() {
        let view = present(connection: "disconnected", arranged: false, accessibility: true)
        XCTAssertEqual(view.steps.map(\.state), [.done, .current, .pending, .done])
    }

    func testSavedArrangementIsNotShownDoneWhileDisconnected() {
        let view = present(connection: "disconnected", arranged: true)
        XCTAssertEqual(view.steps[2].state, .pending)
    }

    func testReadyControllingAndSwitchingCompleteSetup() {
        let ready = present()
        XCTAssertTrue(ready.setupComplete)
        XCTAssertEqual(ready.tone, .ready)
        XCTAssertEqual(ready.steps.map(\.state), [.done, .done, .done, .done])
        XCTAssertTrue(present(controlling: true).setupComplete)
        XCTAssertTrue(present(video: "preparing").setupComplete)
        XCTAssertEqual(present(video: "preparing").tone, .busy)
    }

    func testMenuSymbolDistinguishesWhoOwnsThePointer() {
        XCTAssertEqual(present(controlling: true, remote: false).menuSymbol, "cursorarrow")
        XCTAssertEqual(present(controlling: true, remote: true).menuSymbol, "cursorarrow.motionlines")
        XCTAssertEqual(present(controlling: true, remote: true).headline, "正在操作 Windows")
        XCTAssertNotEqual(present().menuSymbol, present(controlling: true).menuSymbol)
    }

    func testDroppedConnectionIsAWarningButNeverLooksReady() {
        let dropped = present(connection: "disconnected", issue: true)
        XCTAssertEqual(dropped.tone, .warning)
        XCTAssertEqual(dropped.badge, "已中斷")
        XCTAssertFalse(dropped.setupComplete)
        let failed = present(connection: "error")
        XCTAssertEqual(failed.tone, .warning)
        let idle = present(connection: "disconnected")
        XCTAssertEqual(idle.tone, .neutral)
        XCTAssertEqual(idle.badge, "未連線")
    }

    func testMissingControlPermissionIsAWarning() {
        let view = present(accessibility: false)
        XCTAssertEqual(view.tone, .warning)
        XCTAssertEqual(view.steps.last?.state, .current)
    }

    func testMacModeIsNamedInTheHeadline() {
        XCTAssertEqual(present(video: "active").headline, "Mac 延伸桌面已顯示")
        XCTAssertEqual(present(controlling: true, video: "active").headline, "Mac 延伸桌面使用中")
    }
}
