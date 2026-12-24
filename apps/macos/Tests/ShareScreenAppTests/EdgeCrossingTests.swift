import XCTest

@testable import ShareScreenApp

final class EdgeCrossingTests: XCTestCase {
    private let display = CGRect(x: 0, y: 0, width: 1800, height: 1125)
    private let ms: UInt64 = 1_000_000

    private func hold(
        _ settings: EdgeCrossingGuard.Settings, at point: CGPoint, flags: CGEventFlags = [], fullScreen: Bool = false
    ) -> EdgeCrossingGuard.Hold? {
        EdgeCrossingGuard.hold(settings, location: point, display: display, flags: flags, fullScreen: { fullScreen })
    }

    func testDefaultsHoldOnlyCornersAndFullScreen() {
        let defaults = EdgeCrossingGuard.Settings()
        XCTAssertNil(hold(defaults, at: CGPoint(x: 0, y: 500)))
        XCTAssertEqual(hold(defaults, at: CGPoint(x: 0, y: 5)), .corner)
        XCTAssertEqual(hold(defaults, at: CGPoint(x: 1799, y: 1120)), .corner)
        XCTAssertEqual(hold(defaults, at: CGPoint(x: 0, y: 500), fullScreen: true), .fullScreen)
        let off = EdgeCrossingGuard.Settings(corners: false, fullScreen: false, modifier: .none)
        XCTAssertNil(hold(off, at: CGPoint(x: 0, y: 5), fullScreen: true))
    }

    func testARequiredKeyMustBeHeld() {
        let shift = EdgeCrossingGuard.Settings(corners: false, fullScreen: false, modifier: .shift)
        XCTAssertEqual(hold(shift, at: CGPoint(x: 0, y: 500)), .modifier)
        XCTAssertNil(hold(shift, at: CGPoint(x: 0, y: 500), flags: .maskShift))
        XCTAssertEqual(hold(shift, at: CGPoint(x: 0, y: 500), flags: .maskControl), .modifier)
    }

    func testFullScreenIsOnlyAskedWhenNothingElseHolds() {
        var asked = false
        _ = EdgeCrossingGuard.hold(
            EdgeCrossingGuard.Settings(), location: CGPoint(x: 0, y: 2), display: display, flags: [],
            fullScreen: {
                asked = true
                return true
            })
        XCTAssertFalse(asked, "the window list is not read for a corner")
    }

    func testAWindowCoveringTheDisplayIsFullScreen() {
        XCTAssertTrue(EdgeCrossingGuard.fills([display], display: display))
        XCTAssertTrue(EdgeCrossingGuard.fills([CGRect(x: 0, y: 0, width: 1800, height: 1125.5)], display: display))
        XCTAssertFalse(
            EdgeCrossingGuard.fills([CGRect(x: 0, y: 25, width: 1800, height: 1100)], display: display),
            "a zoomed window below the menu bar is not full screen")
        XCTAssertFalse(EdgeCrossingGuard.fills([], display: display))
    }

    func testAFreeEdgeCrossesAtOnce() {
        var guardrail = EdgeCrossingGuard()
        XCTAssertTrue(guardrail.admit(nil, at: 0))
        XCTAssertEqual(guardrail.heldPushes, 0)
    }

    func testPushingTwiceWithinHalfASecondCrossesAHeldEdge() {
        var guardrail = EdgeCrossingGuard()
        XCTAssertFalse(guardrail.admit(.corner, at: 1000 * ms))
        // Holding the pointer against the edge is still the first push.
        XCTAssertFalse(guardrail.admit(.corner, at: 1300 * ms))
        guardrail.leftEdge()
        XCTAssertTrue(guardrail.admit(.corner, at: 1400 * ms))
        XCTAssertEqual(guardrail.heldPushes, 1)
    }

    func testASlowSecondPushIsHeldAgain() {
        var guardrail = EdgeCrossingGuard()
        XCTAssertFalse(guardrail.admit(.fullScreen, at: 1000 * ms))
        guardrail.leftEdge()
        XCTAssertFalse(guardrail.admit(.fullScreen, at: 1600 * ms))
        guardrail.leftEdge()
        XCTAssertTrue(guardrail.admit(.fullScreen, at: 1900 * ms), "the slow push starts a new pair")
        XCTAssertEqual(guardrail.heldPushes, 2)
    }

    func testReachingAFreePartOfTheEdgeForgetsTheHeldPush() {
        var guardrail = EdgeCrossingGuard()
        XCTAssertFalse(guardrail.admit(.corner, at: 1000 * ms))
        // Sliding along the edge out of the corner crosses without a second push.
        XCTAssertTrue(guardrail.admit(nil, at: 1100 * ms))
        guardrail.leftEdge()
        XCTAssertFalse(guardrail.admit(.corner, at: 1200 * ms), "no stale first push")
    }

    func testTheRulesAreSaved() {
        let directory = NSTemporaryDirectory() + UUID().uuidString
        defer { try? FileManager.default.removeItem(atPath: directory) }
        let store = ConfigStore(directory: directory)
        let app = AppState(store: store, demoProvider: { "{}" })
        XCTAssertEqual(app.edgeCrossing, EdgeCrossingGuard.Settings())
        app.edgeCrossing = EdgeCrossingGuard.Settings(corners: false, fullScreen: true, modifier: .option)
        app.saveConnectionSettings()
        let restored = AppState(store: store, demoProvider: { "{}" })
        XCTAssertEqual(restored.edgeCrossing, app.edgeCrossing)
        XCTAssertEqual(restored.input.crossingSettings, app.edgeCrossing)
    }

    func testThePointerLockKeyIsControlOptionL() {
        XCTAssertTrue(KeyMapping.isPointerLock(code: 37, flags: [.maskControl, .maskAlternate]))
        XCTAssertFalse(KeyMapping.isPointerLock(code: 37, flags: [.maskControl]))
        XCTAssertFalse(KeyMapping.isPointerLock(code: 37, flags: [.maskControl, .maskAlternate, .maskCommand]))
        XCTAssertFalse(KeyMapping.isPointerLock(code: 38, flags: [.maskControl, .maskAlternate]))
    }

    func testTheLockMessageNamesTheComputer() {
        XCTAssertEqual(
            AppState.pointerLockMessage(locked: true, remote: true, peer: "Windows"),
            "游標已鎖定在Windows。再按 Ctrl＋Option＋L 解除")
        XCTAssertTrue(AppState.pointerLockMessage(locked: true, remote: false, peer: "Windows").contains("這台 Mac"))
        XCTAssertFalse(AppState.pointerLockMessage(locked: false, remote: true, peer: "Windows").contains("鎖定在"))
    }
}

final class KeychainWaitTests: XCTestCase {
    func testASlowOpenPointsToTheKeychainPrompt() {
        XCTAssertNil(AppState.keychainWaitMessage(openingFor: 0.4))
        XCTAssertTrue(AppState.keychainWaitMessage(openingFor: 3)?.contains("永遠允許") == true)
    }
}

final class PeerClosedTests: XCTestCase {
    /// The exact message from a 2026-12-23 hardware run.
    private let observed =
        "malformed frame: io: peer closed connection without sending tls close_notify: https://docs.rs/rustls/latest/rustls/manual/_03_howto/index.html#unexpected-eof"

    func testAClosedSocketIsExplainedAndRetried() {
        let issue = WorkspaceIssue.explain(observed)
        XCTAssertEqual(issue?.title, "對方關閉了連線")
        XCTAssertEqual(issue?.action, .retryConnection)
        XCTAssertTrue(RecoveryPolicy.retryable(observed))
    }

    func testAnUnknownCodeDropsLibraryLinks() {
        let issue = WorkspaceIssue.explain("weird: thing happened: https://example.invalid/x")
        XCTAssertEqual(issue?.title, "連線發生未預期的錯誤")
        XCTAssertFalse(issue?.detail.contains("https://") ?? true)
        XCTAssertTrue(issue?.detail.hasSuffix("weird: thing happened") ?? false)
    }

    /// Hardware run 2026-12-23: the Mac app was stopped for 6 seconds.
    func testAMacThatStoppedAnsweringIsExplainedAndRetried() {
        let issue = WorkspaceIssue.explain("controller-unresponsive")
        XCTAssertEqual(issue?.title, "這台 Mac 的 ShareScreen 曾暫停回應")
        XCTAssertEqual(issue?.action, .retryConnection)
        XCTAssertTrue(RecoveryPolicy.retryable("controller-unresponsive"))
    }
}

final class OpenFailureTests: XCTestCase {
    /// Hardware run 2026-12-23: the keychain refused the identity (CSSMERR_CSP_OPERATION_AUTH_DENIED)
    /// and the card said only "connection status could not be read".
    func testAnOpenFailureNamesItsCause() {
        XCTAssertEqual(
            WorkspaceIssue.explain("identity-unavailable: platform: keychain read failed")?.title, "無法讀取這台 Mac 的配對身分")
        XCTAssertEqual(WorkspaceIssue.explain("not-paired")?.action, .reviewPairing)
        XCTAssertEqual(WorkspaceIssue.explain("trust-unavailable")?.title, "無法讀取已配對電腦清單")
    }
}

final class ForegroundWatchTests: XCTestCase {
    func testActivationThatIsStillArrivingIsNotATakeover() {
        var watch = ForegroundWatch()
        watch.start(now: 0, active: false)
        XCTAssertNil(watch.check(now: 200_000_000, active: false))
        XCTAssertNil(watch.check(now: 400_000_000, active: true))
        XCTAssertEqual(watch.check(now: 600_000_000, active: false), .lost)
    }
    func testNoForegroundWithinTheGracePeriodPauses() {
        var watch = ForegroundWatch()
        watch.start(now: 0, active: false)
        XCTAssertNil(watch.check(now: 1_400_000_000, active: false))
        XCTAssertEqual(watch.check(now: 1_600_000_000, active: false), .neverGained)
    }
    func testAForegroundHeldAtTheHandoffIsLostAtOnce() {
        var watch = ForegroundWatch()
        watch.start(now: 0, active: true)
        XCTAssertEqual(watch.check(now: 200_000_000, active: false), .lost)
    }
}

final class EnvironmentStopTests: XCTestCase {
    /// Hardware run 2026-12-24: a terminal turned secure input on by itself for about a second,
    /// and control ended the whole connection.
    func testSecureInputPausesAndKeepsTheConnection() {
        XCTAssertEqual(EnvironmentStop.evaluate(trusted: true, secure: true)?.disposition, .pause)
        XCTAssertNil(EnvironmentStop.evaluate(trusted: true, secure: false))
    }
    func testRevokedPermissionStillDisconnects() {
        XCTAssertEqual(EnvironmentStop.evaluate(trusted: false, secure: true)?.disposition, .disconnect)
        XCTAssertEqual(EnvironmentStop.evaluate(trusted: false, secure: false)?.disposition, .disconnect)
    }
}

final class PeerRejectedTests: XCTestCase {
    /// Hardware run 2026-12-24: after Windows revoked this Mac, reconnecting showed
    /// "unexpected error" with the raw rustls alert and offered a retry that cannot succeed.
    func testARevokedPairingAsksToPairAgain() {
        let raw = "malformed frame: io: received fatal alert: HandshakeFailure"
        XCTAssertEqual(WorkspaceIssue.explain(raw)?.title, "對方不再接受這台 Mac")
        XCTAssertEqual(WorkspaceIssue.explain(raw)?.action, .reviewPairing)
        XCTAssertFalse(RecoveryPolicy.retryable(raw))
    }
}

@MainActor
final class SymmetricPairingTests: XCTestCase {
    func testEitherComputerCanShowOrEnterTheCode() {
        XCTAssertEqual(WorkspaceUI.showCode, "顯示配對碼")
        XCTAssertEqual(WorkspaceUI.enterCode, "輸入對方的配對碼")
        XCTAssertFalse(WorkspaceUI.receiverCodeHint.contains("主控"))
        XCTAssertFalse(WorkspaceUI.receiverApproveHint.contains("主控"))
    }

    func testSavedDeviceKeepsTheNameWithoutTheRequestAddress() {
        XCTAssertEqual(ReceiverState.deviceName("24DHJR3-2022Q4（169.254.27.166）"), "24DHJR3-2022Q4")
        XCTAssertEqual(ReceiverState.deviceName("書房電腦"), "書房電腦")
        XCTAssertEqual(ReceiverState.deviceName("（10.0.0.2）"), "（10.0.0.2）")
    }
}
