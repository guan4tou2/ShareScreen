import XCTest

@testable import ShareScreenApp

final class QualityTests: XCTestCase {
    func testQuality() {
        XCTAssertTrue(StreamProfile().compatible(nil))
        let high = StreamProfile(height: 2160, fps: 60, hevc: true)
        XCTAssertEqual(high.width, 3840)
        XCTAssertFalse(high.compatible("0.12.0"))
        XCTAssertTrue(high.compatible("0.13.0-dev"))
        XCTAssertEqual(StreamProfile(height: 123).normalized, StreamProfile())
        var rate = RateControl()
        var current = 100
        for _ in 0..<3 { current = rate.target(base: 100, current: current, rtt: 120, sent: 20, dropped: 0) }
        XCTAssertEqual(current, 75)
        for _ in 0..<8 { current = rate.target(base: 100, current: current, rtt: 5, sent: 30, dropped: 0) }
        XCTAssertEqual(current, 85)
    }
    func testOptions() {
        let options = InputOptions(invert: true, accelerate: true, swap: true)
        for code in UInt16(0)...130 { XCTAssertEqual(options.mapped(options.mapped(code)), code) }
        XCTAssertEqual(options.mapped(55), 59)
        XCTAssertEqual(options.motion(1, dx: 1, dy: 0), 1)
        XCTAssertEqual(options.motion(1, dx: 100, dy: 0), 1.75)
    }
}

extension QualityTests {
    func testDeviceSwitch() throws {
        let directory = FileManager.default.temporaryDirectory.appendingPathComponent(UUID().uuidString)
        defer { try? FileManager.default.removeItem(at: directory) }
        let store = ConfigStore(directory: directory.path)
        let a = String(repeating: "a", count: 64)
        let b = String(repeating: "b", count: 64)
        let app = AppState(store: store)
        app.expectedFingerprint = a
        app.remoteAddress = "192.168.1.1:80"
        app.pointerGain = 2.2
        app.invertScroll = true
        app.streamProfile.height = 1440
        app.saveConnectionSettings()
        app.remoteAddress = "192.168.1.2:80"
        app.selectProfile(b, pairedNow: true)
        XCTAssertFalse(app.invertScroll)
        XCTAssertFalse(app.clipboardSync)
        XCTAssertEqual(app.streamProfile.height, 1080)
        let reloaded = AppState(store: store)
        reloaded.selectProfile(a)
        XCTAssertEqual(reloaded.remoteAddress, "192.168.1.1:80")
        XCTAssertEqual(reloaded.pointerGain, 2.2)
        XCTAssertTrue(reloaded.invertScroll)
        XCTAssertEqual(reloaded.streamProfile.height, 1440)
    }
    func testFallback() {
        let adapter = NetworkAdapter(id: "x", name: "x", kind: "wifi", up: true, addresses: [], link_speed_bps: nil)
        let a = LinkCandidate(address: "a", adapter: adapter)
        let b = LinkCandidate(address: "b", adapter: adapter)
        let c = LinkCandidate(address: "c", adapter: adapter)
        XCTAssertEqual(LinkCandidate.retryOrder([a, b, b, c], failed: "a", denied: ["c": .distantFuture]), [b, a])
    }
    func testFileWire() {
        let file = SharedFile(name: "x", bytes: Data("abc".utf8))
        XCTAssertEqual(file?.wire, "ShareScreen-File/1:eA==:YWJj")
        XCTAssertEqual(SharedFile(wire: "ShareScreen-File/1:eA==:YWJj"), file)
        XCTAssertNil(SharedFile(wire: "ShareScreen-File/1:eA==:!"))
        XCTAssertNil(SharedFile(name: "x", bytes: Data(count: SharedFile.limit + 1)))
        XCTAssertEqual(SharedFile(name: "../a", bytes: Data())?.displayName, "..a")
    }
}
