import CoreGraphics
import XCTest

@testable import ShareScreenApp

final class KeyMappingTests: XCTestCase {
    func testUsesWindowsVirtualKeysInsteadOfPassingMacCodes() {
        XCTAssertEqual(KeyMapping.virtualKey(0), 65)
        XCTAssertEqual(KeyMapping.virtualKey(36), 13)
        XCTAssertEqual(KeyMapping.virtualKey(123), 37)
        XCTAssertEqual(KeyMapping.virtualKey(59), 162)
        XCTAssertEqual(KeyMapping.virtualKey(62), 163)
        XCTAssertNil(KeyMapping.virtualKey(63))
    }
    func testEmergencyRequiresEscapeControlAndOption() {
        XCTAssertTrue(KeyMapping.isEmergency(code: 53, flags: [.maskControl, .maskAlternate]))
        XCTAssertFalse(KeyMapping.isEmergency(code: 53, flags: .maskControl))
        XCTAssertFalse(KeyMapping.isEmergency(code: 0, flags: [.maskControl, .maskAlternate]))
    }
    func testNavigationKeysRemainDistinctFromNumericKeypad() {
        for (mac, vk): (UInt16, UInt32) in [
            (123, 0x25), (124, 0x27), (125, 0x28), (126, 0x26), (115, 0x24), (119, 0x23), (116, 0x21), (121, 0x22),
            (117, 0x2E),
        ] {
            XCTAssertEqual(KeyMapping.virtualKey(mac), vk)
        }
        XCTAssertEqual(KeyMapping.virtualKey(91), 0x68)
        XCTAssertEqual(KeyMapping.virtualKey(84), 0x62)
        XCTAssertNotEqual(KeyMapping.virtualKey(126), KeyMapping.virtualKey(91))
        XCTAssertNotEqual(KeyMapping.virtualKey(125), KeyMapping.virtualKey(84))
    }
}
