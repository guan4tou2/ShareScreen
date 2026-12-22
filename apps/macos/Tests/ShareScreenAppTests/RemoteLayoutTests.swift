import XCTest

@testable import ShareScreenApp

final class RemoteLayoutTests: XCTestCase {
    func makeState() -> AppState {
        AppState(
            store: ConfigStore(directory: NSTemporaryDirectory() + UUID().uuidString),
            demoProvider: {
                """
                {"ok":true,"demo":true,"display_set":{"mac":{"id":"mac","name":"Mac","logical":{"x":0,"y":0,"size":{"width":100,"height":100}},"ppi":{"scaled":100}},"latitude":{"id":"demo-latitude","name":"Latitude","logical":{"x":100,"y":0,"size":{"width":100,"height":100}},"ppi":{"scaled":100}},"dell":{"id":"demo-dell","name":"Dell","logical":{"x":200,"y":0,"size":{"width":100,"height":100}},"ppi":{"scaled":100}}}}
                """
            })
    }
    func testVerifiedInventoryReplacesDemoAndConvertsDPI() {
        let app = makeState()
        app.connectionState = "connected"
        app.remoteMonitors = [
            RemoteMonitor(id: "win-laptop", name: "Latitude", x: 0, y: 0, width: 1920, height: 1080, scale: 150),
            RemoteMonitor(id: "win-dell", name: "Dell", x: 1920, y: 0, width: 1920, height: 1080, scale: 100),
        ]
        app.loadRemoteLayout()
        XCTAssertEqual(app.blocks.map(\.id), ["mac", "win-laptop", "win-dell"])
        XCTAssertEqual(app.blocks[1].width, 1280)
        XCTAssertEqual(app.blocks[1].height, 720)
        XCTAssertFalse(app.blocks.contains(where: { $0.demo }))
        XCTAssertNil(app.inlineError)
        XCTAssertNotEqual(
            app.layout.working, app.layout.baseline, "Remote arrangement must be applied before controlling")
    }
    func testUnconnectedAndDuplicateInventoryDoNotReplaceLayout() {
        let app = makeState()
        let original = app.layout.working
        app.remoteMonitors = [
            RemoteMonitor(id: "duplicate", name: "A", x: 0, y: 0, width: 1920, height: 1080, scale: 100)
        ]
        app.loadRemoteLayout()
        XCTAssertEqual(app.layout.working, original)
        app.connectionState = "connected"
        app.remoteMonitors.append(app.remoteMonitors[0])
        app.loadRemoteLayout()
        XCTAssertEqual(app.layout.working, original)
    }
    func testInvalidRemoteSizesCannotOverflowConversion() {
        let app = makeState()
        let original = app.layout.working
        app.connectionState = "connected"
        app.remoteMonitors = [
            RemoteMonitor(id: "bad", name: "Bad", x: 0, y: 0, width: Int64.max, height: 1080, scale: 100)
        ]
        app.loadRemoteLayout()
        XCTAssertEqual(app.layout.working, original)
    }
    func testInventoryPollingKeepsInstructionsAndPermissionErrorsReadable() {
        let app = makeState()
        let monitors = [RemoteMonitor(id: "win", name: "Windows", x: 0, y: 0, width: 1920, height: 1080, scale: 100)]
        let snapshot = SessionSnapshot(state: "connected", error: nil, peer_fingerprint: "peer", monitors: monitors)
            .fromSameRelease
        app.updateConnection(snapshot)
        app.loadRemoteLayout()
        let instruction = app.connectionMessage
        app.updateConnection(snapshot)
        XCTAssertEqual(app.connectionMessage, instruction)
        app.connectionMessage = "請先授予輔助使用權限"
        app.updateConnection(snapshot)
        XCTAssertEqual(app.connectionMessage, "請先授予輔助使用權限")
        app.updateConnection(
            SessionSnapshot(state: "error", error: "heartbeat-timeout", peer_fingerprint: "peer", monitors: []))
        XCTAssertEqual(app.connectionMessage, "heartbeat-timeout")
        XCTAssertTrue(app.remoteMonitors.isEmpty)
        XCTAssertFalse(app.controlling)
    }
}
