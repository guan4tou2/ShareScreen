import CoreGraphics
import XCTest

@testable import ShareScreenApp

final class InputMethodGestureTests: XCTestCase {
    func testHardwareInputSource179DoesNotStopOrRepeatTheSwitch() {
        var gesture = InputMethodGesture()
        XCTAssertEqual(
            gesture.handle(type: .keyDown, code: 179, flags: [], mode: .shift, timestamp: 1_000_000_000), .switchMethod)
        XCTAssertEqual(
            gesture.handle(
                type: .keyDown, code: 179, flags: [], repeated: true, mode: .shift, timestamp: 1_010_000_000), .consume)
        XCTAssertEqual(
            gesture.handle(type: .keyUp, code: 179, flags: [], mode: .shift, timestamp: 1_020_000_000), .consume)
        XCTAssertEqual(
            gesture.handle(type: .keyDown, code: 179, flags: [], mode: .shift, timestamp: 1_100_000_000), .switchMethod)
        XCTAssertEqual(
            gesture.handle(type: .keyDown, code: 179, flags: .maskShift, otherKeysHeld: true, mode: .shift), .consume)
    }
    func testFnPhysicalAndInputSourceRepresentationsToggleOnceInEitherOrder() {
        var gesture = InputMethodGesture()
        _ = gesture.handle(
            type: .flagsChanged, code: 63, flags: .maskSecondaryFn, mode: .shift, timestamp: 1_000_000_000)
        XCTAssertEqual(
            gesture.handle(type: .keyDown, code: 179, flags: [], mode: .shift, timestamp: 1_020_000_000), .switchMethod)
        XCTAssertEqual(
            gesture.handle(type: .flagsChanged, code: 63, flags: [], mode: .shift, timestamp: 1_040_000_000), .consume)
        gesture.reset()
        _ = gesture.handle(
            type: .flagsChanged, code: 63, flags: .maskSecondaryFn, mode: .shift, timestamp: 2_000_000_000)
        XCTAssertEqual(
            gesture.handle(type: .flagsChanged, code: 63, flags: [], mode: .shift, timestamp: 2_020_000_000),
            .switchMethod)
        XCTAssertEqual(
            gesture.handle(type: .keyDown, code: 179, flags: [], mode: .shift, timestamp: 2_030_000_000), .consume)
        XCTAssertEqual(
            gesture.handle(type: .keyDown, code: 179, flags: [], mode: .shift, timestamp: 3_000_000_000), .switchMethod)
    }
    func testFnStandaloneModifierAndKeyEventsSwitchOnlyOnce() {
        var gesture = InputMethodGesture()
        XCTAssertEqual(gesture.handle(type: .flagsChanged, code: 63, flags: .maskSecondaryFn, mode: .shift), .consume)
        XCTAssertEqual(gesture.handle(type: .keyDown, code: 63, flags: .maskSecondaryFn, mode: .shift), .consume)
        XCTAssertEqual(
            gesture.handle(type: .keyDown, code: 63, flags: .maskSecondaryFn, repeated: true, mode: .shift), .consume)
        XCTAssertEqual(gesture.handle(type: .flagsChanged, code: 63, flags: [], mode: .shift), .switchMethod)
        XCTAssertEqual(gesture.handle(type: .keyUp, code: 63, flags: [], mode: .shift), .consume)
        // Some keyboards report only down/up, rather than modifier changes.
        XCTAssertEqual(gesture.handle(type: .keyDown, code: 63, flags: [], mode: .controlSpace), .consume)
        XCTAssertEqual(gesture.handle(type: .keyUp, code: 63, flags: [], mode: .controlSpace), .switchMethod)
    }
    func testFnArrowAndHeldModifiersNeverTriggerAdditionalSwitch() {
        var gesture = InputMethodGesture()
        _ = gesture.handle(type: .flagsChanged, code: 63, flags: .maskSecondaryFn, mode: .shift)
        XCTAssertEqual(gesture.handle(type: .keyDown, code: 115, flags: .maskSecondaryFn, mode: .shift), .unhandled)
        XCTAssertEqual(gesture.handle(type: .keyUp, code: 115, flags: .maskSecondaryFn, mode: .shift), .unhandled)
        XCTAssertEqual(gesture.handle(type: .flagsChanged, code: 63, flags: [], mode: .shift), .consume)
        _ = gesture.handle(type: .keyDown, code: 63, flags: .maskShift, otherKeysHeld: true, mode: .shift)
        XCTAssertEqual(gesture.handle(type: .keyUp, code: 63, flags: [], mode: .shift), .consume)
        _ = gesture.handle(type: .keyDown, code: 63, flags: [], mode: .shift)
        gesture.reset()
        XCTAssertEqual(gesture.handle(type: .keyUp, code: 63, flags: [], mode: .shift), .consume)
    }
    func testCapsPhysicalPressAndDuplicateEventsNeverToggleTwice() {
        var gesture = InputMethodGesture()
        let physical = CGEventFlags(rawValue: InputMethodGesture.capsPhysicalMask)
        for _ in 0..<3 {
            XCTAssertEqual(gesture.handle(type: .flagsChanged, code: 57, flags: physical, mode: .shift), .switchMethod)
            XCTAssertEqual(gesture.handle(type: .keyDown, code: 57, flags: physical, mode: .shift), .consume)
            XCTAssertEqual(
                gesture.handle(type: .keyDown, code: 57, flags: physical, repeated: true, mode: .shift), .consume)
            XCTAssertEqual(gesture.handle(type: .flagsChanged, code: 57, flags: [], mode: .shift), .consume)
            XCTAssertEqual(gesture.handle(type: .keyUp, code: 57, flags: [], mode: .shift), .consume)
        }
        gesture.reset()
        XCTAssertEqual(
            gesture.handle(type: .flagsChanged, code: 57, flags: .maskAlphaShift, mode: .shift), .switchMethod)
        XCTAssertEqual(gesture.handle(type: .flagsChanged, code: 57, flags: .maskAlphaShift, mode: .shift), .consume)
        XCTAssertEqual(gesture.handle(type: .flagsChanged, code: 57, flags: [], mode: .shift), .switchMethod)
    }
    func testOriginalCapsAndHeldKeysArePreservedWithoutSyntheticModifierRelease() {
        var gesture = InputMethodGesture()
        XCTAssertEqual(gesture.handle(type: .keyDown, code: 57, flags: [], mode: .original), .capsLock)
        _ = gesture.handle(type: .keyUp, code: 57, flags: [], mode: .original)
        XCTAssertEqual(
            gesture.handle(type: .keyDown, code: 57, flags: .maskControl, otherKeysHeld: true, mode: .shift), .capsLock)
        _ = gesture.handle(type: .keyDown, code: 63, flags: [], mode: .original)
        XCTAssertEqual(gesture.handle(type: .keyUp, code: 63, flags: [], mode: .original), .consume)
        XCTAssertEqual(gesture.handle(type: .keyDown, code: 0, flags: [], mode: .shift), .unhandled)
    }
    func testShortcutPreferencePersistsAndOldConfigLoadsDefault() {
        let directory = NSTemporaryDirectory() + UUID().uuidString
        defer { try? FileManager.default.removeItem(atPath: directory) }
        let app = AppState(store: ConfigStore(directory: directory))
        XCTAssertEqual(app.inputMethodShortcut, .shift)
        app.inputMethodShortcut = .windowsSpace
        app.saveConnectionSettings()
        XCTAssertEqual(AppState(store: ConfigStore(directory: directory)).inputMethodShortcut, .windowsSpace)
        var store = ConfigStore(directory: directory)
        var old = StoredConfigV1()
        old.inputMethodShortcut = "unknown-future-option"
        XCTAssertNoThrow(try store.save(old))
        XCTAssertEqual(AppState(store: store).inputMethodShortcut, .shift)
        old.inputMethodShortcut = nil
        XCTAssertNoThrow(try store.save(old))
        XCTAssertEqual(AppState(store: store).inputMethodShortcut, .shift)
    }
}
