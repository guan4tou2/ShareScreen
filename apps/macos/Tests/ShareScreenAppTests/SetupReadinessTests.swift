import Combine
import XCTest

@testable import ShareScreenApp

final class SetupReadinessTests: XCTestCase {
    private func state() -> SetupReadiness {
        SetupReadiness(
            paired: true, connection: .connected, arrangementReady: true,
            accessibility: true, controlling: false, videoPhase: .off)
    }
    func testFirstRunAndPairingNeverOfferControl() {
        var value = state()
        value.paired = false
        XCTAssertEqual(value.step, .pair)
        value.pairing = true
        XCTAssertEqual(value.step, .pairing)
        XCTAssertTrue(value.busy)
    }
    func testReconnectAndErrorsGiveAnActionInsteadOfFalseReady() {
        var value = state()
        value.connection = .error
        XCTAssertEqual(value.step, .connect)
        XCTAssertEqual(value.button, "重新連線")
        value.connection = .reconnecting
        XCTAssertEqual(value.step, .connecting)
        XCTAssertTrue(value.busy)
        value.connection = .disconnected
        XCTAssertEqual(value.step, .connect)
    }
    func testArrangementAndPermissionGateTheActualNextStep() {
        var value = state()
        value.arrangementReady = false
        value.accessibility = false
        XCTAssertEqual(value.step, .arrange)
        value.arrangementReady = true
        XCTAssertEqual(value.step, .permission)
        value.accessibility = true
        XCTAssertEqual(value.step, .ready)
        XCTAssertFalse(value.busy)
        // The basic control path does not require optional screen recording.
        value.accessibility = false
        XCTAssertEqual(value.step, .permission, "A previous ready state is not persisted")
    }
    func testStopRemainsAvailableDuringRuntimeChangesAndUnknownModeWaits() {
        var value = state()
        value.controlling = true
        value.connection = .error
        value.accessibility = false
        XCTAssertEqual(value.step, .controlling)
        XCTAssertFalse(value.busy)
        value.controlling = false
        value.videoPhase = .presented
        XCTAssertEqual(value.step, .switching)
        XCTAssertTrue(value.busy)
    }
    func testLayoutReadinessUsesCurrentInventoryAndAppliedArrangement() {
        let directory = NSTemporaryDirectory() + UUID().uuidString
        defer { try? FileManager.default.removeItem(atPath: directory) }
        let app = AppState(
            store: ConfigStore(directory: directory),
            demoProvider: {
                """
                {"ok":true,"demo":true,"display_set":{"mac":{"id":"mac","name":"Mac","logical":{"x":0,"y":0,"size":{"width":100,"height":100}},"ppi":{"scaled":100}},"latitude":{"id":"demo-win","name":"Windows","logical":{"x":100,"y":0,"size":{"width":100,"height":100}},"ppi":{"scaled":100}},"dell":null}}
                """
            })
        app.connectionState = .connected
        app.remoteMonitors = [
            RemoteMonitor(id: "win", name: "Windows", x: 0, y: 0, width: 1920, height: 1080, scale: 125)
        ]
        XCTAssertFalse(app.arrangementReady, "Saved demo layout is not a live arrangement")
        app.loadRemoteLayout()
        XCTAssertFalse(app.arrangementReady)
        app.apply()
        XCTAssertTrue(app.arrangementReady)
        app.remoteMonitors = [
            RemoteMonitor(id: "win", name: "Windows", x: 0, y: 0, width: 2560, height: 1440, scale: 125)
        ]
        XCTAssertFalse(app.arrangementReady, "Resolution changes require a fresh arrangement")
        app.remoteMonitors = [
            RemoteMonitor(id: "win", name: "Windows", x: 0, y: 0, width: Int64.max, height: 1080, scale: 0)
        ]
        XCTAssertFalse(app.arrangementReady, "Invalid inventory must not overflow or divide by zero")
    }
    func testOnlyAnUnambiguousExternalMonitorCanBeSelectedAutomatically() {
        let directory = NSTemporaryDirectory() + UUID().uuidString
        defer { try? FileManager.default.removeItem(atPath: directory) }
        let app = AppState(store: ConfigStore(directory: directory))
        var internalDisplay = RemoteMonitor(
            id: "internal", name: "Latitude", x: 0, y: 0, width: 1920, height: 1080, scale: 125)
        internalDisplay.is_internal = true
        var dell = RemoteMonitor(id: "external", name: "Dell", x: 1920, y: 0, width: 1920, height: 1080, scale: 100)
        dell.is_internal = false
        app.updateConnection(
            SessionSnapshot(state: "connected", error: nil, peer_fingerprint: nil, monitors: [internalDisplay, dell])
                .fromSameRelease)
        XCTAssertEqual(app.receiverMonitor, "external")
        app.receiverMonitor = ""
        var unknown = dell
        unknown.is_internal = nil
        app.updateConnection(
            SessionSnapshot(
                state: "connected", error: nil, peer_fingerprint: nil, monitors: [internalDisplay, unknown]
            ).fromSameRelease)
        XCTAssertEqual(app.receiverMonitor, "")
    }
}

final class SessionPhaseTests: XCTestCase {
    func testSessionNamesMapToCasesAndUnknownNamesToTheRestingCase() {
        XCTAssertEqual(ConnectionPhase(session: "connected"), .connected)
        // The in-app Windows update was removed in 0.15; its old phase reads as disconnected.
        XCTAssertEqual(ConnectionPhase(session: "updating"), .disconnected)
        XCTAssertEqual(ConnectionPhase(session: "error"), .error)
        XCTAssertEqual(ConnectionPhase(session: "later-phase"), .disconnected)
        XCTAssertEqual(VideoPhase(session: "presented"), .presented)
        XCTAssertEqual(VideoPhase(session: "later-phase"), .off)
        XCTAssertEqual(PairingPhase(session: "waiting_approval"), .waitingApproval)
        XCTAssertEqual(PairingPhase(session: "error"), .failed)
        XCTAssertEqual(PairingPhase(session: "later-phase"), .failed, "an unknown pairing phase never completes")
    }
    func testGroupsUsedByTheInterface() {
        XCTAssertEqual([VideoPhase.off, .error].map(\.isIdle), [true, true])
        XCTAssertEqual(
            [VideoPhase.preparing, .ready, .active, .presented, .stopping].map(\.isIdle),
            [false, false, false, false, false])
        XCTAssertEqual([VideoPhase.preparing, .ready].map(\.isStarting), [true, true])
        XCTAssertTrue(VideoPhase.active.isSettled)
        XCTAssertFalse(VideoPhase.stopping.isSettled)
        XCTAssertEqual(
            [ConnectionPhase.disconnected, .error, .connecting, .connected].map(\.isIdle), [true, true, false, false])
        XCTAssertEqual(
            [PairingPhase.connecting, .waitingApproval, .idle, .failed, .complete].map(\.isBusy),
            [true, true, false, false, false])
    }
}

final class AppStoreTests: XCTestCase {
    func testAChangeReachesItsStoreAndAppStateButNotTheOtherStores() {
        let app = RemoteLayoutTests().makeState()
        var counts = (app: 0, connection: 0, stream: 0, arrangement: 0, pairing: 0)
        let observers = [
            app.objectWillChange.sink { counts.app += 1 },
            app.connection.objectWillChange.sink { counts.connection += 1 },
            app.stream.objectWillChange.sink { counts.stream += 1 },
            app.arrangement.objectWillChange.sink { counts.arrangement += 1 },
            app.pairingStore.objectWillChange.sink { counts.pairing += 1 },
        ]
        app.videoPhase = .preparing
        XCTAssertEqual(app.stream.phase, .preparing)
        XCTAssertEqual(counts.stream, 1)
        XCTAssertEqual(counts.app, 1)
        XCTAssertEqual(counts.connection + counts.arrangement + counts.pairing, 0)
        app.connection.phase = .connected
        XCTAssertEqual(app.connectionState, .connected)
        XCTAssertEqual(counts.app, 2)
        XCTAssertEqual(counts.stream, 1)
        withExtendedLifetime(observers) {}
    }
}

final class TypedInputTests: XCTestCase {
    func testTheEventsTheInputControllerSendsTakeTheTypedPath() {
        XCTAssertEqual(
            TypedInput(["kind": "move", "monitor": "m1", "x": Int64(640), "y": 360]),
            .move(monitor: "m1", x: 640, y: 360))
        XCTAssertEqual(
            TypedInput(["kind": "button", "button": "right", "down": true]), .button(right: true, down: true))
        XCTAssertEqual(TypedInput(["kind": "key", "vk": UInt32(65), "down": false]), .key(vk: 65, down: false))
        XCTAssertEqual(TypedInput(["kind": "key", "vk": 0x10, "down": true]), .key(vk: 16, down: true))
        XCTAssertEqual(
            TypedInput(["kind": "scroll", "horizontal": false, "delta": -120]), .scroll(horizontal: false, delta: -120))
    }
    func testOtherKindsAndBadFieldsKeepTheJSONPath() {
        XCTAssertNil(TypedInput(["kind": "release_all", "returning_to_mac": true]))
        XCTAssertNil(TypedInput(["kind": "move", "x": 1, "y": 1]))
        XCTAssertNil(TypedInput(["kind": "button", "button": "middle", "down": true]))
        XCTAssertNil(TypedInput(["kind": "key", "vk": -1, "down": true]))
        XCTAssertNil(TypedInput(["kind": "key", "vk": 65]))
        XCTAssertNil(TypedInput(["kind": "scroll", "delta": 120]))
    }
}
