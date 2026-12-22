import XCTest

@testable import ShareScreenApp

final class RemoteInputSourceTests: XCTestCase {
    func testTapAndChord() {
        var mode = RemoteInputSource()
        var count = 0
        func toggle() -> Bool {
            count += 1
            return true
        }
        for key: UInt16 in [56, 60] {
            XCTAssertFalse(mode.handle(key, down: true, held: [], toggle: toggle))
            XCTAssertFalse(mode.handle(key, down: false, held: [key], toggle: toggle))
        }
        XCTAssertEqual(count, 2)
        _ = mode.handle(56, down: true, held: [], toggle: toggle)
        _ = mode.handle(0, down: true, held: [56], toggle: toggle)
        _ = mode.handle(56, down: false, held: [56], toggle: toggle)
        _ = mode.handle(56, down: true, held: [], toggle: toggle)
        mode.cancelTap()
        _ = mode.handle(56, down: false, held: [56], toggle: toggle)
        XCTAssertEqual(count, 2)
        for down in [true, true, false] { XCTAssertTrue(mode.handle(57, down: down, held: [], toggle: toggle)) }
        XCTAssertEqual(count, 3)
        XCTAssertFalse(mode.handle(57, down: true, held: [], toggle: { false }))
    }
}
