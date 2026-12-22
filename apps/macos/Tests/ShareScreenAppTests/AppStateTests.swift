import XCTest

@testable import ShareScreenApp

final class AppStateTests: XCTestCase {
    func demo() -> String {
        func display(_ id: String, _ x: Int) -> [String: Any] {
            [
                "id": id, "name": id, "logical": ["x": x, "y": 0, "size": ["width": 100, "height": 100]],
                "ppi": ["scaled": 100],
            ]
        }
        return String(
            data: try! JSONSerialization.data(withJSONObject: [
                "ok": true, "demo": true,
                "display_set": [
                    "mac": display("mac", 0), "latitude": display("demo-latitude", 100),
                    "dell": display("demo-dell", 200),
                ],
            ]), encoding: .utf8)!
    }
    func testDragSaveRestartCancelAndRefresh() throws {
        let directory = FileManager.default.temporaryDirectory.appendingPathComponent(UUID().uuidString)
        defer { try? FileManager.default.removeItem(at: directory) }
        let store = ConfigStore(directory: directory.path)
        let state = AppState(store: store, demoProvider: { self.demo() })
        XCTAssertEqual(state.blocks.count, 3)
        XCTAssertNil(state.inlineError)
        state.drag(id: "demo-dell", dx: 0, dy: 50)
        XCTAssertEqual(state.blocks.last?.y, 50)
        state.apply()
        XCTAssertNil(state.alertMessage)
        let restarted = AppState(store: store, demoProvider: { self.demo() })
        XCTAssertEqual(restarted.blocks.last?.y, 50)
        XCTAssertEqual(restarted.blocks.last?.demo, true)
        restarted.restoreDefault()
        XCTAssertEqual(restarted.blocks.last?.y, 0)
        restarted.cancel()
        XCTAssertEqual(restarted.blocks.last?.y, 50)
        restarted.refreshDisplays()
        XCTAssertEqual(restarted.blocks.last?.y, 50)
    }
    func testInvalidDraftCannotOverwriteSavedLayout() throws {
        let directory = FileManager.default.temporaryDirectory.appendingPathComponent(UUID().uuidString)
        defer { try? FileManager.default.removeItem(at: directory) }
        let store = ConfigStore(directory: directory.path)
        let state = AppState(store: store, demoProvider: { self.demo() })
        state.apply()
        let original = try Data(contentsOf: store.fileURL)
        // A malformed/restored draft still must not overwrite the saved layout;
        // ordinary drag now repairs this gap automatically.
        var invalid = state.blocks
        invalid[2].x += 300
        let data = try JSONEncoder().encode(AppState.Arrangement(blocks: invalid))
        state.layout.replaceWorking(String(data: data, encoding: .utf8)!)
        state.reloadWorking()
        XCTAssertNotNil(state.inlineError)
        state.apply()
        XCTAssertEqual(try Data(contentsOf: store.fileURL), original)
    }
    func testCorruptGeometryRecoversWithoutOverwritingOriginal() throws {
        let directory = FileManager.default.temporaryDirectory.appendingPathComponent(UUID().uuidString)
        defer { try? FileManager.default.removeItem(at: directory) }
        var store = ConfigStore(directory: directory.path)
        var config = StoredConfigV1()
        config.layout = "{\"blocks\":[]}"
        try store.save(config)
        let original = try Data(contentsOf: store.fileURL)
        let state = AppState(store: store, demoProvider: { self.demo() })
        XCTAssertEqual(state.blocks.count, 3)
        XCTAssertNotNil(state.alertMessage)
        XCTAssertEqual(try Data(contentsOf: store.fileURL), original)
    }
}

extension AppStateTests {
    func testWindowsDeskInvitationDoesNotGrantScreenSharing() {
        let dir = FileManager.default.temporaryDirectory.appendingPathComponent(UUID().uuidString)
        defer { try? FileManager.default.removeItem(at: dir) }
        let app = AppState(store: ConfigStore(directory: dir.path), demoProvider: { self.demo() })
        app.connectionState = "connected"
        app.controlling = true
        app.expectedFingerprint = String(repeating: "a", count: 64)
        app.routeFingerprint = "different"
        app.handleWorkspaceRequest(3)
        XCTAssertFalse(app.windowsDeskRequest)
        app.routeFingerprint = app.expectedFingerprint
        app.videoPhase = "preparing"
        app.handleWorkspaceRequest(3)
        XCTAssertFalse(app.windowsDeskRequest)
        app.videoPhase = "active"
        app.handleWorkspaceRequest(3)
        XCTAssertTrue(app.windowsDeskRequest)
        XCTAssertFalse(app.allowWindowsModes)
        app.handleWorkspaceRequest(1)
        XCTAssertEqual(app.videoPhase, "active")
        app.stopControl()
        XCTAssertFalse(app.windowsDeskRequest)
        XCTAssertNil(app.deskStatus)
    }
}
