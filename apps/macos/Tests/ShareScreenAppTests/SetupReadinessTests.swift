import XCTest

@testable import ShareScreenApp

final class SetupReadinessTests: XCTestCase {
    private func state() -> SetupReadiness {
        SetupReadiness(
            paired: true, connection: "connected", arrangementReady: true,
            accessibility: true, controlling: false, videoPhase: "off")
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
        value.connection = "error"
        XCTAssertEqual(value.step, .connect)
        XCTAssertEqual(value.button, "重新連線")
        value.connection = "reconnecting"
        XCTAssertEqual(value.step, .connecting)
        XCTAssertTrue(value.busy)
        value.connection = "disconnected"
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
        value.connection = "error"
        value.accessibility = false
        XCTAssertEqual(value.step, .controlling)
        XCTAssertFalse(value.busy)
        value.controlling = false
        value.videoPhase = "future-in-progress"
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
        app.connectionState = "connected"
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
