import XCTest

@testable import ShareScreenApp

final class GeneralDisplayTests: XCTestCase {
    func monitor(_ index: Int) -> RemoteMonitor {
        var m = RemoteMonitor(
            id: "windows-\(index)", name: "螢幕 \(index)", x: Int64(index * 1920), y: 0, width: 1920, height: 1080,
            scale: 100)
        m.is_internal = false
        m.stable_id = "physical-\(index)"
        return m
    }
    func state(_ directory: String, native: @escaping () -> [NativeDisplay] = { [] }) -> AppState {
        AppState(
            store: ConfigStore(directory: directory),
            demoProvider: {
                """
                {"ok":true,"demo":true,"display_set":{"mac":{"id":"mac","name":"Mac","logical":{"x":0,"y":0,"size":{"width":100,"height":100}},"ppi":{"scaled":100}},"latitude":{"id":"demo-win","name":"Windows","logical":{"x":100,"y":0,"size":{"width":100,"height":100}},"ppi":{"scaled":100}},"dell":null}}
                """
            }, nativeDisplayProvider: native)
    }
    func testGenericDesktopWithSevenWindowsDisplaysCanBeArrangedSavedAndReloaded() {
        let directory = NSTemporaryDirectory() + UUID().uuidString
        defer { try? FileManager.default.removeItem(atPath: directory) }
        let app = state(directory)
        app.connectionState = "connected"
        app.remoteMonitors = (0..<7).map(monitor)
        app.receiverMonitor = "windows-3"
        app.loadRemoteLayout()
        XCTAssertEqual(app.blocks.count, 8)
        XCTAssertNil(app.inlineError)
        XCTAssertEqual(
            app.blocks.filter(\.dell).count, 1, "Legacy receiver marker is not applied to every external monitor")
        app.apply()
        XCTAssertTrue(app.arrangementReady)
        let loaded = state(directory)
        loaded.connectionState = "connected"
        loaded.remoteMonitors = app.remoteMonitors
        loaded.loadRemoteLayout()
        loaded.apply()
        XCTAssertTrue(loaded.arrangementReady)
        XCTAssertEqual(loaded.blocks.count, 8)
    }
    func testOneInternalLaptopPanelAndOtherResolutionsAreExplicitReceiverChoices() {
        let directory = NSTemporaryDirectory() + UUID().uuidString
        defer { try? FileManager.default.removeItem(atPath: directory) }
        let app = state(directory)
        app.connectionState = "connected"
        var panel = monitor(0)
        panel.is_internal = true
        app.remoteMonitors = [panel]
        app.receiverMonitor = panel.id
        app.videoSupported = true
        app.loadRemoteLayout()
        app.apply()
        XCTAssertTrue(app.macModeTargetReady)
        app.selectReceiver(panel.id)
        var external = monitor(1)
        external.stable_id = "second-panel"
        app.updateConnection(
            SessionSnapshot(
                state: "connected", error: nil, peer_fingerprint: nil, monitors: [panel, external],
                video_supported: true
            ).fromSameRelease)
        XCTAssertEqual(
            app.receiverMonitor, panel.id, "Inventory polling must preserve an explicit internal-panel selection")
        var high = RemoteMonitor(id: "4k", name: "Generic 4K", x: 0, y: 0, width: 3840, height: 2160, scale: 150)
        high.is_internal = false
        app.remoteMonitors = [high]
        app.receiverMonitor = high.id
        app.loadRemoteLayout()
        app.apply()
        XCTAssertTrue(app.macModeTargetReady)
        app.receiverMonitor = "missing"
        XCTAssertFalse(app.macModeTargetReady)
    }
    func testMultipleMacDisplaysAndHotplugAffectTheActualReadiness() {
        let directory = NSTemporaryDirectory() + UUID().uuidString
        defer { try? FileManager.default.removeItem(atPath: directory) }
        func native(_ id: UInt32, _ x: Int64) -> NativeDisplay {
            let block = AppState.Block(
                id: "local-\(id)", name: "Mac 螢幕", x: x, y: 0, width: 100, height: 100, ppi: 100, dell: false)
            return NativeDisplay(
                block: block, displayID: id, bounds: CGRect(x: Int(x), y: 0, width: 100, height: 100),
                stableID: "local-physical-\(id)")
        }
        var locals = [native(900, 0), native(901, 100)]
        let app = state(directory, native: { locals })
        app.connectionState = "connected"
        app.remoteMonitors = [monitor(0), monitor(1), monitor(2)]
        app.loadRemoteLayout()
        app.apply()
        XCTAssertTrue(app.arrangementReady)
        XCTAssertEqual(app.blocks.count, 5)
        app.renameDisplay(id: "local-900", name: "Mac 左側")
        app.renameDisplay(id: "local-901", name: "Mac 右側")
        XCTAssertEqual(app.displayName(for: app.blocks[0]), "Mac 左側")
        XCTAssertEqual(app.displayName(for: app.blocks[1]), "Mac 右側")
        locals.removeLast()
        XCTAssertFalse(app.arrangementReady)
        app.loadRemoteLayout()
        app.restoreDefault()
        app.apply()
        XCTAssertTrue(app.arrangementReady)
        XCTAssertEqual(app.blocks.count, 4)
    }
    func testAboveSafetyLimitKeepsTheExistingDraftAndExplainsTheLimit() {
        let directory = NSTemporaryDirectory() + UUID().uuidString
        defer { try? FileManager.default.removeItem(atPath: directory) }
        let app = state(directory)
        let before = app.layout.working
        app.connectionState = "connected"
        app.remoteMonitors = (0..<8).map(monitor)
        app.loadRemoteLayout()
        XCTAssertEqual(app.layout.working, before)
        XCTAssertTrue(app.connectionMessage.contains("8"))
        XCTAssertFalse(app.arrangementReady)
    }
}
