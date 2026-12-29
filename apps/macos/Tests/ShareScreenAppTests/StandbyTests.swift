import XCTest

@testable import ShareScreenApp

/// Task 3.1: peer standby settings, defaults for new devices and the one-click button.
final class StandbyTests: XCTestCase {
    func testStandbySettingsRoundTripAndDefaultToAsking() throws {
        let old = try JSONDecoder().decode(StoredConfigV1.self, from: Data(#"{"version":1}"#.utf8))
        XCTAssertNil(old.standbyMode)
        XCTAssertEqual(StandbyMode(rawValue: old.standbyMode ?? "") ?? .ask, .ask)
        var config = StoredConfigV1()
        config.standbyMode = StandbyMode.auto.rawValue
        config.standbyVideo = true
        let data = try JSONEncoder().encode(config)
        let text = String(decoding: data, as: UTF8.self)
        XCTAssertTrue(text.contains(#""standby_mode":"auto""#))
        let back = try JSONDecoder().decode(StoredConfigV1.self, from: data)
        XCTAssertEqual(back.standbyMode, "auto")
        XCTAssertEqual(back.standbyVideo, true)
        XCTAssertNil(StandbyMode(rawValue: "always"), "unknown values fall back to asking")
    }
    func testANewDeviceSharesControlAndCommand() {
        XCTAssertEqual(InputOptions.newDevice.modifierMode, .shared)
        XCTAssertEqual(InputOptions().modifierMode, .standard, "saved settings keep what they had")
    }
    func testOneButtonConnectsAndControls() {
        let readiness = SetupReadiness(
            paired: true, connection: .disconnected, arrangementReady: false, accessibility: true,
            controlling: false, videoPhase: .off)
        XCTAssertEqual(readiness.step, .connect)
        XCTAssertEqual(readiness.button, "連線並控制")
    }
    func testStandbyNeverStartsWhileBusyOrOff() {
        let directory = NSTemporaryDirectory() + "standby-" + UUID().uuidString
        defer { try? FileManager.default.removeItem(atPath: directory) }
        let app = AppState(store: ConfigStore(directory: directory), demoProvider: { "{}" })
        app.standbyMode = .off
        app.resumeStandby()
        XCTAssertFalse(app.hostReceiver.standby)
        app.standbyMode = .ask
        app.connectionState = .connecting
        app.resumeStandby()
        XCTAssertFalse(app.hostReceiver.standby)
        XCTAssertTrue(app.hostReceiver.free)
    }
}
