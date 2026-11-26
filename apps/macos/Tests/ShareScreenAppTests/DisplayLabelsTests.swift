import XCTest

@testable import ShareScreenApp

final class DisplayLabelsTests: XCTestCase {
    func testSystemCodesHaveReadableNamesWhileEDIDNamesRemain() {
        XCTAssertEqual(
            DisplayLabels.name(
                raw: "CGDisplay#1", windows: false, internalDisplay: nil, external: false, hostName: "Test-MacBook-Pro"),
            "MacBook Pro")
        XCTAssertEqual(
            DisplayLabels.name(
                raw: "\\\\.\\DISPLAY1", windows: true, internalDisplay: true, external: false, hostName: ""),
            "Windows 筆電")
        XCTAssertEqual(
            DisplayLabels.name(
                raw: "DELL SE2722H", windows: true, internalDisplay: false, external: true, hostName: ""),
            "DELL SE2722H")
        XCTAssertEqual(
            DisplayLabels.name(
                raw: "\\\\.\\DISPLAY2", windows: true, internalDisplay: nil, external: false, hostName: ""),
            "Windows 螢幕")
    }
    func testNamesPersistWithPhysicalBindingAndCancelRestoresTheSavedName() throws {
        let directory = NSTemporaryDirectory() + UUID().uuidString
        defer { try? FileManager.default.removeItem(atPath: directory) }
        let app = AppState(store: ConfigStore(directory: directory))
        var monitor = RemoteMonitor(
            id: "win", name: "\\\\.\\DISPLAY1", x: 0, y: 0, width: 1920, height: 1080, scale: 125)
        monitor.is_internal = true
        monitor.stable_id = "physical-panel"
        app.connectionState = "connected"
        app.remoteMonitors = [monitor]
        app.loadRemoteLayout()
        app.renameDisplay(id: "win", name: "Latitude 筆電")
        app.apply()
        XCTAssertEqual(app.monitorName(monitor), "Latitude 筆電")
        app.renameDisplay(id: "win", name: "暫時名稱")
        app.cancel()
        XCTAssertEqual(app.monitorName(monitor), "Latitude 筆電")
        let restarted = AppState(store: ConfigStore(directory: directory))
        var changed = RemoteMonitor(
            id: "new-gdi-id", name: monitor.name, x: 0, y: 0, width: 1920, height: 1080, scale: 125)
        changed.is_internal = true
        changed.stable_id = monitor.stable_id
        restarted.remoteMonitors = [changed]
        XCTAssertEqual(restarted.monitorName(changed), "Latitude 筆電")
        restarted.renameDisplay(id: changed.id, name: " ")
        XCTAssertEqual(restarted.monitorName(changed), "Windows 筆電")
    }
    func testMagneticPreviewDoesNotEditDraftUntilDrop() {
        let directory = NSTemporaryDirectory() + UUID().uuidString
        defer { try? FileManager.default.removeItem(atPath: directory) }
        let app = AppState(store: ConfigStore(directory: directory))
        app.connectionState = "connected"
        app.remoteMonitors = [
            RemoteMonitor(id: "win", name: "Windows", x: 0, y: 0, width: 1920, height: 1080, scale: 100)
        ]
        app.loadRemoteLayout()
        let before = app.blocks
        XCTAssertNotNil(app.dragPreview(id: "win", dx: 500, dy: 0, radius: 60))
        XCTAssertEqual(app.blocks, before)
        app.drag(id: "win", dx: 500, dy: 0, radius: 60)
        XCTAssertNil(app.inlineError)
        XCTAssertEqual(app.blocks.first(where: { $0.id == "win" })?.x, before.first(where: { $0.id == "win" })?.x)
    }
}
