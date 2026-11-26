import XCTest

@testable import ShareScreenApp

final class PointerHandoffBarrierTests: XCTestCase {
    func testNativeHandoffUsesTheMonotonicClockRatherThanAnEmptyEventTimestamp() {
        var barrier = PointerHandoffBarrier()
        let before = DispatchTime.now().uptimeNanoseconds
        barrier.positionedNow()
        let after = DispatchTime.now().uptimeNanoseconds
        XCTAssertTrue(barrier.discards(before))
        XCTAssertFalse(barrier.discards(after + 1))
    }
    func testQueuedDetachedMotionIsDiscardedButNewMovementPassesImmediately() {
        var barrier = PointerHandoffBarrier()
        XCTAssertFalse(barrier.discards(90))
        barrier.positioned(at: 100)
        XCTAssertTrue(barrier.discards(90))
        XCTAssertTrue(barrier.discards(100))
        XCTAssertFalse(barrier.discards(101), "No fixed waiting interval after return")
        XCTAssertTrue(barrier.discards(99), "A late queued old location cannot undo the warp")
    }
    func testRestartAndMissingTimestampDoNotTrapLocalInput() {
        var barrier = PointerHandoffBarrier()
        barrier.positioned(at: 100)
        XCTAssertFalse(barrier.discards(0))
        barrier.reset()
        XCTAssertFalse(barrier.discards(1))
        XCTAssertFalse(barrier.discards(100))
    }
    func testLaterReturnReplacesThePreviousBoundaryWithoutMovingItBackwards() {
        var barrier = PointerHandoffBarrier()
        barrier.positioned(at: 100)
        barrier.positioned(at: 200)
        XCTAssertTrue(barrier.discards(150))
        XCTAssertFalse(barrier.discards(201))
        barrier.positioned(at: 50)
        XCTAssertTrue(barrier.discards(150))
    }
    func testOldNativeEdgePositionWouldUndoReturnButIsFilteredBeforeRouting() throws {
        let test = NativeInputRouterTests()
        let router = try NativeInputRouter(layout: test.layout, ids: ["main", "laptop", "receiver"])
        let back = try XCTUnwrap(router.step(x: 1800, y: 500, dx: -1, dy: 0))
        XCTAssertEqual(back.id, "main")
        // A pre-warp event queued at the old Mac edge re-enters Windows if
        // interpreted as a fresh local position after ownership has returned.
        XCTAssertEqual(router.step(x: 1799, y: 500, dx: 1, dy: 0)?.id, "laptop")
        var barrier = PointerHandoffBarrier()
        barrier.positioned(at: 100)
        XCTAssertTrue(barrier.discards(99))
        XCTAssertFalse(barrier.discards(101))  // An intentional recross remains possible.
    }
}
