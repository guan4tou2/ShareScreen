import XCTest

@testable import ShareScreenApp

final class EncodedFrameGateTests: XCTestCase {
    func testLateFramesAreNeverSentAsCurrentPictures() {
        XCTAssertTrue(EncodedFrameGate.isFresh(0))
        XCTAssertTrue(EncodedFrameGate.isFresh(150))
        XCTAssertFalse(EncodedFrameGate.isFresh(151))
        XCTAssertFalse(EncodedFrameGate.isFresh(-1))
        XCTAssertFalse(EncodedFrameGate.isFresh(.nan))
        XCTAssertFalse(EncodedFrameGate.isFresh(.infinity))
    }
    func testBackpressureIsBoundedAndCompletionReturnsCreditOnce() {
        let gate = EncodedFrameGate(clock: { 0 })
        let first = gate.acquire(generation: 1)!
        let second = gate.acquire(generation: 1)!
        XCTAssertNil(gate.acquire(generation: 1))
        XCTAssertEqual(gate.snapshot().droppedFPS, 1)
        XCTAssertNotNil(gate.complete(first))
        XCTAssertNil(gate.complete(first))
        XCTAssertNotNil(gate.acquire(generation: 1))
        XCTAssertNotNil(gate.complete(second))
    }
    func testResetRejectsOldCallbackWithoutConsumingNewCredit() {
        let gate = EncodedFrameGate(clock: { 0 })
        let old = gate.acquire(generation: 1)!
        gate.reset()
        let fresh = gate.acquire(generation: 2)!
        XCTAssertNotEqual(old, fresh)
        XCTAssertNil(gate.complete(old))
        XCTAssertEqual(gate.complete(fresh)?.ticket.generation, 2)
    }
    func testTimingAndRollingMeasurementsExpire() {
        var now: UInt64 = 0
        let gate = EncodedFrameGate(clock: { now })
        let id = gate.acquire(generation: 1)!
        now = 80_000_000
        let complete = gate.complete(id)!
        XCTAssertEqual(complete.ageMS, 80)
        gate.recordResult(sent: true, ageMS: complete.ageMS)
        XCTAssertEqual(gate.snapshot().sentFPS, 1)
        XCTAssertEqual(gate.snapshot().averageEncodeMS, 80)
        now = 3_000_000_000
        XCTAssertEqual(gate.snapshot().capturedFPS, 0)
        XCTAssertEqual(gate.snapshot().sentFPS, 0)
    }
}
