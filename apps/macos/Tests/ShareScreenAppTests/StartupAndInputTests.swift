import Combine
import XCTest

@testable import ShareScreenApp

final class StartupAndInputTests: XCTestCase {
    private let peer = String(repeating: "a", count: 64)
    private let target = RemoteMonitor(
        id: "external", name: "Test", x: 1920, y: 0, width: 1920, height: 1080, scale: 100)

    func testWaitSummaryIncludesImmediateEventsAndThreshold() {
        var stats = PointerRoutingStats()
        for time: UInt64 in [0, 10_000_000, 50_000_000, 51_000_000] {
            stats.recordWait(nanoseconds: time)
        }
        XCTAssertEqual(stats.waitSamples, 4)
        XCTAssertEqual(stats.waitsOver50MS, 1)
        XCTAssertTrue(stats.waitSummary.contains("25.00%"))
    }

    func testStaticDesktopCanUseSlowFirstKeyframeOnly() {
        XCTAssertTrue(EncodedFrameGate.accepts(450, first: true))
        XCTAssertFalse(EncodedFrameGate.accepts(450, first: false))
        XCTAssertTrue(EncodedFrameGate.accepts(150, first: false))
        for invalid in [2001.0, -1.0, .nan, .infinity] {
            XCTAssertFalse(EncodedFrameGate.accepts(invalid, first: true))
        }
    }

    func testCaptureInventoryCanLagDisplayRegistration() async throws {
        var calls = 0
        let display = try await VirtualDisplayRegistration.lookup(
            current: { true },
            read: {
                calls += 1
                return calls == 3 ? 42 : nil
            }, delay: {})
        XCTAssertEqual(display, 42)
        XCTAssertEqual(calls, 3)
        var delays = 0
        let missing: Int? = try await VirtualDisplayRegistration.lookup(
            current: { true }, read: { nil }, delay: { delays += 1 })
        XCTAssertNil(missing)
        XCTAssertEqual(delays, 5)
    }

    func testSupersededDisplayCannotStartAfterLookupReturns() async throws {
        var current = true
        do {
            _ = try await VirtualDisplayRegistration.lookup(
                current: { current },
                read: {
                    current = false
                    return 42
                }, delay: { XCTFail("cancelled") })
            XCTFail("superseded display")
        } catch is CancellationError {}
    }

    func testRetryRestrictedToSamePeerTargetProfileAndInitialTimeout() {
        let retry = StreamStartupRetry(peer: peer, monitor: target, profile: StreamProfile())
        let timeout = VideoSnapshot(phase: "error", stream_id: 9, monitor: target.id, error: "first-frame-timeout")
        func permitted(
            _ phase: VideoPhase, _ peer: String?, _ monitor: RemoteMonitor?, _ profile: StreamProfile = .init()
        )
            -> Bool
        {
            retry.permits(timeout, phase: phase, peer: peer, monitor: monitor, profile: profile)
        }
        XCTAssertTrue(permitted(.ready, peer, target))
        XCTAssertTrue(permitted(.preparing, peer, target))
        for phase in [VideoPhase.active, .off, .stopping, .error, .presented] {
            XCTAssertFalse(permitted(phase, peer, target))
        }
        XCTAssertFalse(permitted(.ready, "different", target))
        XCTAssertFalse(permitted(.ready, peer, nil))
        XCTAssertFalse(permitted(.ready, peer, target, StreamProfile(height: 1440)))
        let error = VideoSnapshot(phase: "error", stream_id: 9, monitor: target.id, error: "decoder error")
        XCTAssertFalse(retry.permits(error, phase: .ready, peer: peer, monitor: target, profile: .init()))
    }

    func testVideoRecoveryRequiresActiveSameTargetAndTransportFailure() {
        let policy = StreamStartupRetry(peer: peer, monitor: target, profile: .init())
        let broken = VideoSnapshot(phase: "error", stream_id: 9, monitor: target.id, error: "Broken pipe (os error 32)")
        XCTAssertTrue(policy.permits(broken, phase: .active, peer: peer, monitor: target, profile: .init()))
        for state in [VideoPhase.off, .stopping, .preparing, .error] {
            XCTAssertFalse(policy.permits(broken, phase: state, peer: peer, monitor: target, profile: .init()))
        }
        XCTAssertFalse(policy.permits(broken, phase: .active, peer: "other", monitor: target, profile: .init()))
        XCTAssertFalse(policy.permits(broken, phase: .active, peer: peer, monitor: nil, profile: .init()))
    }

    func testStopPreventsLateReadyAndActiveSnapshotsFromTakingControl() {
        let app = RemoteLayoutTests().makeState()
        app.streamRequest = 9
        app.videoPhase = .ready
        app.startupRetry = StreamStartupRetry(peer: peer, monitor: target, profile: .init())
        app.stopMacMode(resumeControl: false)
        XCTAssertNil(app.startupRetry)
        for phase in ["ready", "active"] {
            app.updateVideo(VideoSnapshot(phase: phase, stream_id: 9, monitor: target.id, error: nil))
            XCTAssertEqual(app.videoPhase, .stopping)
            XCTAssertFalse(app.controlling)
            XCTAssertFalse(app.streamStarting)
        }
    }

    func testTelemetryDoesNotRedrawWorkspaceForEveryLatencySample() {
        let app = RemoteLayoutTests().makeState()
        var publications = 0
        let observer = app.objectWillChange.sink { publications += 1 }
        func snapshot(_ latency: Double, _ age: UInt64) -> NetworkSnapshot {
            .init(
                supported: true, local_endpoint: "a", peer_endpoint: "b", rtt_ms: latency, rtt_age_ms: 0,
                remote: nil, report_age_ms: age, video_mbps: 1)
        }
        app.networkSnapshot = snapshot(1, 100)
        XCTAssertEqual(publications, 1)
        app.networkSnapshot = snapshot(2, 200)
        app.pointerRoutingStats.moves += 1
        app.telemetry.send()
        XCTAssertEqual(publications, 1)
        app.networkSnapshot = snapshot(3, 16_000)
        XCTAssertEqual(publications, 2)
        observer.cancel()
    }

    func testOnlyVisibleExtensionSamplesCursorPicture() {
        var location = CGPoint(x: 5, y: 5)
        var reads = 0
        let sender = CursorOverlaySender(
            location: { location }, display: { CGRect(x: 0, y: 0, width: 100, height: 100) },
            currentPicture: { _ in
                reads += 1
                return nil
            }, sendPosition: { _, _ in true }, sendPicture: { _ in true })
        sender.refreshPicture()
        sender.setSuspended(true)
        sender.refreshPicture()
        sender.setSuspended(false)
        location.x = 200
        sender.refreshPicture()
        XCTAssertEqual(reads, 1)
    }
}

/// Task 3.1: settings change while in use, each through a safe stop.
final class LiveChangeTests: XCTestCase {
    func testAStandbySettingChangedDuringASessionWaitsForItToEnd() {
        let app = RemoteLayoutTests().makeState()
        app.hostReceiver.phase = "connected"
        app.restartStandby()
        XCTAssertNotNil(app.hostReceiver.restartAfterSession, "applied once the session ends")
        app.hostReceiver.stop()
        XCTAssertNil(app.hostReceiver.restartAfterSession, "a full stop starts fresh next time")
    }
    func testQualityChangeStopsTheStreamThenStartsItAgain() {
        let app = RemoteLayoutTests().makeState()
        app.connectionState = .connected
        app.preferredMode = "mac"
        app.streamRequest = 9
        app.videoPhase = .active
        app.restartStreamIfLive()
        XCTAssertTrue(app.restartStreamAfterStop)
        XCTAssertEqual(app.videoPhase, .stopping)
        // Once stopped, it starts again (here the start is refused: nothing is arranged).
        app.updateVideo(VideoSnapshot(phase: "off", stream_id: 9, monitor: nil, error: nil))
        XCTAssertFalse(app.restartStreamAfterStop)
        XCTAssertEqual(app.videoMessage, "請先連線、載入並套用排列，再選擇接收螢幕")
    }
    func testNoRestartWithoutARunningStream() {
        let app = RemoteLayoutTests().makeState()
        app.connectionState = .connected
        app.preferredMode = "mac"
        for phase in [VideoPhase.off, .preparing, .ready, .stopping, .error] {
            app.videoPhase = phase
            app.restartStreamIfLive()
            XCTAssertFalse(app.restartStreamAfterStop, "\(phase)")
        }
    }
    func testDisconnectForgetsAPendingRestart() {
        let app = RemoteLayoutTests().makeState()
        app.restartStreamAfterStop = true
        app.disconnect()
        XCTAssertFalse(app.restartStreamAfterStop)
    }
    func testModifierChangeWhileIdleOnlySavesTheChoice() {
        let app = RemoteLayoutTests().makeState()
        let next: WindowsModifierMode = app.windowsModifiers == .shared ? .swapped : .shared
        app.changeModifiers(next)
        XCTAssertEqual(app.windowsModifiers, next)
        XCTAssertFalse(app.controlling)
    }
    func testSwitchingNeedsASavedArrangementAndAKnownDevice() {
        let app = RemoteLayoutTests().makeState()
        let before = app.expectedFingerprint
        app.switchDevice(String(repeating: "f", count: 64))  // not a paired device
        XCTAssertEqual(app.expectedFingerprint, before)
    }
}
