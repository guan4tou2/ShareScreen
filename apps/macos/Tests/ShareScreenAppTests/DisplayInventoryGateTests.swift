import XCTest

@testable import ShareScreenApp

final class DisplayInventoryGateTests: XCTestCase {
    func testThousandsOfMovesUseOneStableInventoryRead() {
        let gate = DisplayInventoryGate()
        var reads = 0
        for _ in 0..<10_000 {
            XCTAssertTrue(
                gate.check {
                    reads += 1
                    return true
                })
        }
        XCTAssertEqual(reads, 1)
    }
    func testDisplayChangeInvalidatesBeforeTheNextMove() {
        let gate = DisplayInventoryGate()
        XCTAssertTrue(gate.check { return true })
        gate.invalidate()
        XCTAssertFalse(gate.check { return false })
        XCTAssertFalse(gate.check { return false }, "A failed inventory must never be cached as valid")
    }
    func testPeriodicValidationDetectsChangeEvenWithoutNotification() {
        let gate = DisplayInventoryGate()
        XCTAssertTrue(gate.check { return true })
        XCTAssertFalse(gate.check(force: true) { return false })
        XCTAssertFalse(gate.check { return false })
    }
    func testNotificationDuringReadCannotValidateAnObsoleteSnapshot() {
        let gate = DisplayInventoryGate()
        XCTAssertFalse(
            gate.check {
                gate.invalidate()
                return true
            })
        var reads = 0
        XCTAssertTrue(
            gate.check {
                reads += 1
                return true
            })
        XCTAssertEqual(reads, 1)
    }
    func testOriginUpdateRunsAgainAfterInvalidationWithoutContinuousReads() {
        let gate = DisplayInventoryGate()
        var origin = 0
        XCTAssertTrue(
            gate.check {
                origin = 1800
                return true
            })
        gate.invalidate()
        XCTAssertTrue(
            gate.check {
                origin = 5896
                return true
            })
        XCTAssertTrue(
            gate.check {
                XCTFail("No repeated native read during stable motion")
                return false
            })
        XCTAssertEqual(origin, 5896)
    }
}
