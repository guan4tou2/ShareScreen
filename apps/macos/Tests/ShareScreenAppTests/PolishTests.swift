import AppKit
import SwiftUI
import XCTest

@testable import ShareScreenApp

/// Task 4.5: pairing code, device names and the inline file confirmation.
final class PolishTests: XCTestCase {
    func testPairingCodeIsGroupedAndCountsDown() {
        XCTAssertEqual(PairingCode.grouped("481207"), "481 207")
        XCTAssertEqual(PairingCode.grouped("12"), "12")
        let shown = Date(timeIntervalSince1970: 1000)
        XCTAssertEqual(PairingCode.secondsLeft(shownAt: shown, now: shown), 120)
        XCTAssertEqual(PairingCode.secondsLeft(shownAt: shown, now: shown.addingTimeInterval(119.5)), 1)
        XCTAssertEqual(PairingCode.secondsLeft(shownAt: shown, now: shown.addingTimeInterval(500)), 0)
    }
    func testCodeStartsItsClock() {
        let host = ReceiverState()
        XCTAssertNil(host.codeShownAt)
        host.code = "481207"
        XCTAssertNotNil(host.codeShownAt)
        host.code = ""
        XCTAssertNil(host.codeShownAt)
    }
    func testDevicesShowSavedNamesBeforeFingerprints() throws {
        let dir = FileManager.default.temporaryDirectory.appendingPathComponent(UUID().uuidString)
        defer { try? FileManager.default.removeItem(at: dir) }
        let app = AppState(store: ConfigStore(directory: dir.path), demoProvider: { "{}" })
        let fingerprint = String(repeating: "ab", count: 32)
        XCTAssertEqual(app.deviceLabel(fingerprint), "裝置 abababab")
        var profile = app.currentProfile
        profile.name = "辦公室桌機"
        app.deviceProfiles[fingerprint] = profile
        XCTAssertEqual(app.deviceLabel(fingerprint), "辦公室桌機")
    }
}
