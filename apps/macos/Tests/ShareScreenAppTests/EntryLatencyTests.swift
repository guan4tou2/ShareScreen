import XCTest

@testable import ShareScreenApp

final class EntryLatencyTests: XCTestCase {
    func testEntryTimingsSeparateBacklogFromCaptureAndEnqueue() {
        var stats = PointerRoutingStats()
        stats.recordEntry(wait: 495_000_000, capture: 10_000_000, send: 1_000_000)
        stats.recordEntry(wait: 0, capture: 2_000_000, send: 3_000_000)
        XCTAssertEqual(stats.entryMeanMS, 8)
        XCTAssertEqual(stats.entryMaxUS, 11_000)
        XCTAssertEqual(stats.entryWaitMaxUS, 495_000)
        XCTAssertEqual(stats.entryCaptureMaxUS, 10_000)
        XCTAssertEqual(stats.entrySendMaxUS, 3_000)
        XCTAssertEqual(stats.returnSamples, 0)
    }

    func testNetworkReadOffMainCoalescesAndPublishesBeforeCallbacks() {
        let app = RemoteLayoutTests().makeState()
        let done = expectation(description: "two completions")
        done.expectedFulfillmentCount = 2
        let inventory = NetworkInventory(adapters: [], listeners: ["test"], error: nil)
        let callback = {
            XCTAssertTrue(Thread.isMainThread)
            XCTAssertEqual(app.localNetwork, inventory)
            XCTAssertFalse(app.networkReadPending)
            done.fulfill()
        }
        app.refreshNetwork(
            read: {
                XCTAssertFalse(Thread.isMainThread)
                return inventory
            }, completion: callback)
        app.refreshNetwork(
            read: {
                XCTFail("duplicate scan")
                return .empty
            }, completion: callback)
        wait(for: [done], timeout: 3)
    }
}
