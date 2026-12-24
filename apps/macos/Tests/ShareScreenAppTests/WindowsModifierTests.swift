import CoreGraphics
import XCTest

@testable import ShareScreenApp

final class WindowsModifierTests: XCTestCase {
    let options = InputOptions(sharedControl: true)

    func testWindowsEditingAndWin() {
        for (code, vk) in [
            (55, 162), (54, 163), (59, 162), (62, 163), (58, 164), (61, 92),
            (8, 67), (9, 86), (7, 88), (0, 65),
        ] {
            XCTAssertEqual(KeyMapping.virtualKey(options.mapped(UInt16(code))), UInt32(vk))
        }
        XCTAssertTrue(KeyMapping.isEmergency(code: 53, flags: [.maskControl, .maskAlternate]))
    }

    /// Windows's own keyboard on the Mac: Ctrl+C copies when Command does Ctrl's work on Windows.
    func testWindowsKeyboardOnTheMac() {
        let ctrl = ReverseInput.key(162)!
        let win = ReverseInput.key(91)!
        XCTAssertEqual(options.macKey(fromWindows: ctrl), 55)
        XCTAssertEqual(options.macKey(fromWindows: win), 59)
        XCTAssertEqual(InputOptions(swap: true).macKey(fromWindows: ctrl), 55)
        XCTAssertEqual(InputOptions().macKey(fromWindows: ctrl), 59)
        XCTAssertEqual(options.macKey(fromWindows: ReverseInput.key(0x43)!), 8)
    }

    func testBothPressAndReleaseOrders() {
        for (cmd, ctrl) in [(UInt16(54), UInt16(62)), (55, 59)] {
            for first in [cmd, ctrl] {
                for last in [cmd, ctrl] {
                    var held = Set<UInt16>()
                    let second = first == cmd ? ctrl : cmd
                    let firstUp = last == cmd ? ctrl : cmd
                    let start = options.modifierChange(first, flags: KeyMapping.modifierFlag(first)!, held: &held)
                    XCTAssertEqual(start?.down, true)
                    XCTAssertNil(options.modifierChange(second, flags: [.maskCommand, .maskControl], held: &held))
                    XCTAssertNil(options.modifierChange(firstUp, flags: KeyMapping.modifierFlag(last)!, held: &held))
                    let end = options.modifierChange(last, flags: [], held: &held)
                    XCTAssertEqual(end?.down, false)
                    XCTAssertEqual(start?.vk, end?.vk)
                    XCTAssertTrue(held.isEmpty)
                    XCTAssertNil(options.modifierChange(last, flags: [], held: &held))
                }
            }
        }
    }

    func testProfileCompatibility() throws {
        let old = Data(#"{"invert":false,"accelerate":true,"swap":true}"#.utf8)
        XCTAssertEqual(try JSONDecoder().decode(InputOptions.self, from: old).modifierMode, .swapped)
        XCTAssertEqual(InputOptions().mapped(55), 55)
        let saved = try JSONEncoder().encode(options)
        XCTAssertEqual(try JSONDecoder().decode(InputOptions.self, from: saved).modifierMode, .shared)
    }
}

final class SharedAccelerationTests: XCTestCase {
    func testSlowIsFineAndFastIsFarButBounded() {
        XCTAssertEqual(RemoteInputController.sharedAcceleration(dx: 1, dy: 0), 0.65, accuracy: 1e-9)
        XCTAssertEqual(RemoteInputController.sharedAcceleration(dx: 0, dy: 0), 0.6, accuracy: 1e-9)
        XCTAssertEqual(RemoteInputController.sharedAcceleration(dx: 30, dy: 40), 2.5, accuracy: 1e-9)
        XCTAssertEqual(RemoteInputController.sharedAcceleration(dx: 300, dy: 0), 2.5, accuracy: 1e-9)
        XCTAssertLessThan(
            RemoteInputController.sharedAcceleration(dx: 4, dy: 0),
            RemoteInputController.sharedAcceleration(dx: 8, dy: 0))
    }
}
