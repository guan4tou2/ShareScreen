import XCTest

@testable import ShareScreenApp

final class WorkspaceGuidanceTests: XCTestCase {
    func testActionableErrorsDoNotExposeRawTokensInMainMessage() {
        let handshake = WorkspaceIssue.explain("transport: handshake-timeout")
        XCTAssertEqual(handshake?.action, .retryConnection)
        XCTAssertFalse(handshake!.title.contains("timeout"))
        XCTAssertEqual(WorkspaceIssue.explain("first-frame-timeout")?.action, .retryExtension)
        XCTAssertEqual(WorkspaceIssue.explain("certificate rejected")?.action, .reviewPairing)
        XCTAssertNil(WorkspaceIssue.explain("尚未連線"))
    }
    func testRecoveryDoesNotRetryIdentityProtocolOrBackendFailures() {
        for value in [
            "trust: rejected", "certificate invalid", "fingerprint mismatch", "protocol mismatch", "backend failed",
            "environment locked",
        ] { XCTAssertFalse(RecoveryPolicy.retryable(value)) }
        XCTAssertTrue(RecoveryPolicy.retryable("handshake-timeout"))
        XCTAssertTrue(RecoveryPolicy.retryable("transport: peer-closed"))
        XCTAssertFalse(RecoveryPolicy.retryable("unknown failure"))
    }
    func testReleaseParsingAndConnectedPeerVersion() {
        XCTAssertLessThan(AppRelease("0.5.7")!, AppRelease("0.6.0-dev")!)
        for invalid in ["", "0.6", "0.6.-1", "0.6.0\n", "0.6.0-attacker", "1.2.99999999"] {
            XCTAssertNil(AppRelease(invalid))
        }
        let app = RemoteLayoutTests().makeState()
        XCTAssertTrue(app.peerVersionMessage.contains("版本相同"))
        app.connectionState = "connected"
        app.peerAppVersion = StreamProfile.release
        XCTAssertTrue(app.peerVersionMessage.contains("與本機版本相同"))
    }
    func testSpeedPresetsAndPreferredModePersistWithoutControlling() {
        let app = RemoteLayoutTests().makeState()
        app.applySpeedPreset(.fast)
        app.peerDisplayName = "工作筆電"
        app.preferredMode = "mac"
        app.saveConnectionSettings()
        let restored = AppState(store: app.store, demoProvider: { "{}" })
        XCTAssertEqual(restored.pointerGain, 2.2)
        XCTAssertEqual(restored.scrollGain, 0.8)
        XCTAssertEqual(restored.preferredMode, "mac")
        XCTAssertEqual(restored.peerDisplayName, "工作筆電")
        XCTAssertFalse(restored.controlling)
        restored.chooseWindowsMode()
        XCTAssertEqual(restored.preferredMode, "windows")
    }
    func testSleepAndExplicitDisconnectNeverResumeInput() {
        let app = RemoteLayoutTests().makeState()
        app.automaticConnection = true
        app.expectedFingerprint = String(repeating: "a", count: 64)
        app.connectionState = "connected"
        app.prepareForSleep()
        XCTAssertFalse(app.controlling)
        XCTAssertEqual(app.videoPhase, "off")
        XCTAssertEqual(app.connectionState, "disconnected")
        XCTAssertTrue(app.connectionMessage.contains("會重新尋找"))
        app.disconnect()
        app.resumeAfterSleep()
        XCTAssertEqual(app.connectionState, "disconnected")
        XCTAssertFalse(app.controlling)
        app.automaticConnection = false
        app.connectionState = "connected"
        app.prepareForSleep()
        XCTAssertFalse(app.connectionMessage.contains("會重新尋找"))
    }
    func testRestoresOnlyUnchangedAppliedGeometryAndBlocksSecurityRecovery() {
        let app = RemoteLayoutTests().makeState()
        let monitors = [RemoteMonitor(id: "win", name: "Windows", x: 0, y: 0, width: 1920, height: 1080, scale: 100)]
        let snapshot = SessionSnapshot(state: "connected", error: nil, peer_fingerprint: "peer", monitors: monitors)
            .fromSameRelease
        app.updateConnection(snapshot)
        app.apply()
        app.disconnect()
        app.updateConnection(snapshot)
        XCTAssertTrue(app.arrangementReady)
        XCTAssertTrue(app.resumeAvailable)
        XCTAssertFalse(app.controlling)
        app.automaticConnection = true
        app.updateConnection(
            SessionSnapshot(state: "error", error: "trust: revoked", peer_fingerprint: "peer", monitors: []))
        XCTAssertEqual(app.connectionState, "error")
        XCTAssertTrue(app.linkMessage.contains("自動恢復已停止"))
        XCTAssertFalse(app.controlling)
    }
    func testSharedPassagesExposeOnlyActualContactAndKeepGapsBlocked() {
        let original = ArrangementGapsTests().blocks
        XCTAssertEqual(DisplayPassage.shared(original).count, 2)
        var closed = original
        closed[1].x = 2927
        let passages = DisplayPassage.shared(closed)
        XCTAssertEqual(passages.count, 3)
        XCTAssertTrue(
            passages.contains {
                $0.first == "main" && $0.second == "win" && $0.x1 == 2927 && $0.y1 == 0 && $0.y2 == 864
            })
        var corner = closed
        corner[1].y = 1125
        XCTAssertFalse(DisplayPassage.shared(corner).contains { $0.first == "main" && $0.second == "win" })
    }
    func testUnexplainedCodesGetAPlainMessageButChineseStatusDoesNot() throws {
        let issue = try XCTUnwrap(WorkspaceIssue.explain("protocol: unexpected-attachment-mode"))
        XCTAssertEqual(issue.title, "連線發生未預期的錯誤")
        XCTAssertTrue(issue.detail.contains("unexpected-attachment-mode"))
        XCTAssertNil(WorkspaceIssue.explain("已建立加密連線；對方回報 1 台螢幕"))
        XCTAssertNil(WorkspaceIssue.explain(""))
    }
}
