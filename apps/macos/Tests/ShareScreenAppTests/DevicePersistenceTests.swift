import XCTest

@testable import ShareScreenApp

final class DevicePersistenceTests: XCTestCase {
    func monitor(_ id: String, _ stable: String, _ internalPanel: Bool) -> RemoteMonitor {
        var result = RemoteMonitor(
            id: id, name: internalPanel ? "Latitude" : "Dell", x: 0, y: 0, width: 100, height: 100, scale: 100)
        result.stable_id = stable
        result.is_internal = internalPanel
        return result
    }
    func testReenumeratedMonitorsKeepPhysicalPositionsAfterRestart() throws {
        let app = RemoteLayoutTests().makeState()
        app.connectionState = .connected
        app.remoteMonitors = [monitor("old-lat", "panel", true), monitor("old-dell", "edid-dell", false)]
        app.loadRemoteLayout()
        app.apply()
        let original = app.blocks
        let restored = AppState(store: app.store, demoProvider: { "{}" })
        // Set deterministic local inventory so this test never needs a real desktop.
        restored.blocks = original
        restored.layout = app.layout
        restored.connectionState = .connected
        restored.remoteMonitors = [monitor("new-dell", "edid-dell", false), monitor("new-lat", "panel", true)]
        restored.loadRemoteLayout()
        XCTAssertEqual(restored.blocks.map(\.id), ["mac", "new-lat", "new-dell"])
        XCTAssertEqual(restored.blocks[1].x, original[1].x)
        XCTAssertEqual(restored.blocks[2].x, original[2].x)
        XCTAssertTrue(restored.blocks[2].dell)
        XCTAssertFalse(restored.blocks[1].dell)
        XCTAssertTrue(restored.remoteLayoutRestored, "every screen matched its saved place")
    }
    func testNewPhysicalDisplayDoesNotInheritReusedGDIPosition() {
        let app = RemoteLayoutTests().makeState()
        app.connectionState = .connected
        app.remoteMonitors = [monitor("lat", "panel", true), monitor("dell", "old-edid", false)]
        app.loadRemoteLayout()
        // Put the known old Dell at another valid location, then reuse its GDI id.
        var original = app.blocks
        original[2].x = -100
        app.blocks = original
        app.remoteMonitors = [monitor("lat", "panel", true), monitor("dell", "new-edid", false)]
        app.loadRemoteLayout()
        XCTAssertEqual(app.blocks[2].x, 200)
        XCTAssertNotEqual(app.blocks[2].x, original[2].x)
        XCTAssertFalse(app.remoteLayoutRestored, "a new screen needs the person to place it")
    }
    func testConnectionOnlySettingsDoNotReportCorruptArrangement() throws {
        let store = ConfigStore(directory: NSTemporaryDirectory() + UUID().uuidString)
        var copy = store
        var config = StoredConfigV1()
        config.pairedPeer = String(repeating: "a", count: 64)
        config.lastAddress = "192.168.1.20:53001"
        try copy.save(config)
        let app = AppState(store: store, demoProvider: { "{}" })
        XCTAssertNil(app.alertMessage)
        XCTAssertEqual(app.expectedFingerprint, config.pairedPeer)
        XCTAssertEqual(app.remoteAddress, config.lastAddress)
    }
    func testDiscoveryIsAValidatedHintAndDoesNotChangePairing() {
        let txt = NetService.data(fromTXTRecord: ["fp": Data(String(repeating: "a", count: 64).utf8)])
        var address = sockaddr_in()
        address.sin_len = UInt8(MemoryLayout<sockaddr_in>.size)
        address.sin_family = sa_family_t(AF_INET)
        address.sin_port = UInt16(53001).bigEndian
        address.sin_addr.s_addr = inet_addr("192.168.1.20")
        let bytes = withUnsafeBytes(of: address) { Data($0) }
        let found = DiscoveredWindows.from(name: "ShareScreen-a", txt: txt, addresses: [bytes])
        XCTAssertEqual(found?.addresses, ["192.168.1.20:53001"])
        XCTAssertNil(
            DiscoveredWindows.from(
                name: "bad", txt: NetService.data(fromTXTRecord: ["fp": Data("forged".utf8)]), addresses: [bytes]))
        let app = RemoteLayoutTests().makeState()
        app.expectedFingerprint = "verified"
        app.chooseDiscovered(found!)
        XCTAssertEqual(app.remoteAddress, "192.168.1.20:53001")
        XCTAssertEqual(app.expectedFingerprint, "verified")
        XCTAssertEqual(app.connectionState, .disconnected)
    }
}
