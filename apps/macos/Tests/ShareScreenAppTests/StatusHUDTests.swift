import AppKit
import XCTest

@testable import ShareScreenApp

/// Task 3.3: the notices and the landing ring never take focus or clicks.
final class StatusHUDTests: XCTestCase {
    func testPanelsNeverTakeFocusOrClicks() {
        let panel = PassThroughPanel(size: CGSize(width: 10, height: 10))
        XCTAssertFalse(panel.canBecomeKey)
        XCTAssertFalse(panel.canBecomeMain)
        XCTAssertTrue(panel.ignoresMouseEvents)
        XCTAssertTrue(panel.styleMask.contains(.nonactivatingPanel))
        XCTAssertFalse(panel.hidesOnDeactivate)
        XCTAssertTrue(panel.collectionBehavior.contains(.canJoinAllSpaces))
    }
    func testShowingANoticeKeepsTheKeyWindowAndHidesAfterwards() {
        let hud = StatusHUD()
        let key = NSApp.keyWindow
        hud.show(.emergencyStop)
        XCTAssertEqual(hud.shown, .emergencyStop)
        XCTAssertTrue(hud.panelForTests?.isVisible == true)
        XCTAssertFalse(hud.panelForTests?.isKeyWindow == true)
        XCTAssertTrue(NSApp.keyWindow === key)
        XCTAssertEqual(StatusHUD.duration, 1.5)
        hud.dismiss()
        XCTAssertNil(hud.shown)
    }
    func testStopReasonsMapToNotices() {
        XCTAssertEqual(HUDEvent.forStop(reason: EnvironmentStop.secureInput.reason), .securePause)
        XCTAssertEqual(HUDEvent.forStop(reason: RemoteInputController.emergencyReason), .emergencyStop)
        XCTAssertNil(HUDEvent.forStop(reason: "連線已中斷"))
    }
    func testNoticesAreShort() {
        let events: [HUDEvent] = [
            .pointerLock(locked: true, remote: true), .pointerLock(locked: true, remote: false),
            .pointerLock(locked: false, remote: false), .securePause, .extendedDesktop(on: true),
            .extendedDesktop(on: false), .emergencyStop,
        ]
        for event in events {
            XCTAssertLessThanOrEqual(event.text.count, 8, event.text)
            XCTAssertNotNil(NSImage(systemSymbolName: event.symbol, accessibilityDescription: nil), event.symbol)
        }
    }
    func testHintsDefaultOnAndRoundTrip() throws {
        let old = try JSONDecoder().decode(StoredConfigV1.self, from: Data(#"{"version":1}"#.utf8))
        XCTAssertNil(old.statusHints)
        var config = StoredConfigV1()
        config.statusHints = false
        let back = try JSONDecoder().decode(StoredConfigV1.self, from: JSONEncoder().encode(config))
        XCTAssertEqual(back.statusHints, false)
    }
}
