import CoreGraphics
import XCTest

@testable import ShareScreenApp

final class RemoteCursorCaptureTests: XCTestCase {
    private final class System {
        var calls: [String] = []
        var canActivate = true
        var hideResult = CGError.success
        var showResult = CGError.success
        var detachResult = CGError.success
        var attachResult = CGError.success
        func capture() -> RemoteCursorCapture {
            RemoteCursorCapture(
                operations: .init(
                    takeForeground: {
                        self.calls.append("activate")
                        return self.canActivate
                    },
                    restoreForeground: { self.calls.append("restore app") },
                    associate: { attach in
                        self.calls.append(attach ? "attach" : "detach")
                        return attach ? self.attachResult : self.detachResult
                    },
                    hide: {
                        self.calls.append("hide")
                        return self.hideResult
                    },
                    show: {
                        self.calls.append("show")
                        return self.showResult
                    }))
        }
    }
    func testCrossingWindowsMonitorsDoesNotDuplicateTheHideAndStopRestoresOnce() {
        let system = System()
        let capture = system.capture()
        XCTAssertNil(capture.enter())
        XCTAssertNil(capture.enter())
        XCTAssertTrue(capture.isEngaged)
        XCTAssertEqual(system.calls, ["activate", "detach", "hide"])
        XCTAssertNil(capture.restore())
        XCTAssertNil(capture.restore())
        XCTAssertFalse(capture.needsRestore)
        XCTAssertEqual(system.calls, ["activate", "detach", "hide", "attach", "show", "restore app"])
        // Another Mac -> Windows crossing must acquire a fresh balanced lease.
        XCTAssertNil(capture.enter())
        XCTAssertNil(capture.restore())
        XCTAssertEqual(system.calls.filter { $0 == "hide" }.count, 2)
        XCTAssertEqual(system.calls.filter { $0 == "show" }.count, 2)
    }
    func testFailedHideRollsBackAssociationAndForegroundWithoutUnbalancedShow() {
        let system = System()
        let capture = system.capture()
        system.hideResult = .failure
        XCTAssertNotNil(capture.enter())
        XCTAssertFalse(capture.isEngaged)
        XCTAssertFalse(capture.needsRestore)
        XCTAssertEqual(system.calls, ["activate", "detach", "hide", "attach", "restore app"])
    }
    func testForegroundOrDetachFailureDoesNotHideOrFreezeTheCursor() {
        let system = System()
        let capture = system.capture()
        system.canActivate = false
        XCTAssertNotNil(capture.enter())
        XCTAssertFalse(capture.needsRestore)
        XCTAssertEqual(system.calls, ["activate"])
        system.canActivate = true
        system.detachResult = .failure
        XCTAssertNotNil(capture.enter())
        XCTAssertFalse(capture.needsRestore)
        XCTAssertEqual(system.calls, ["activate", "activate", "detach", "restore app"])
    }
    func testRestoreAttemptsVisibilityEvenWhenAssociationFailsAndRetriesOnlyPendingWork() {
        let system = System()
        let capture = system.capture()
        XCTAssertNil(capture.enter())
        system.attachResult = .failure
        XCTAssertNotNil(capture.restore())
        XCTAssertFalse(capture.isEngaged)
        XCTAssertTrue(capture.needsRestore)
        XCTAssertEqual(system.calls, ["activate", "detach", "hide", "attach", "show"])
        system.attachResult = .success
        XCTAssertNil(capture.restore())
        XCTAssertFalse(capture.needsRestore)
        XCTAssertEqual(system.calls, ["activate", "detach", "hide", "attach", "show", "attach", "restore app"])
    }
    func testFailedShowRetainsHideBalanceAndBlocksAnotherLeaseUntilRestored() {
        let system = System()
        let capture = system.capture()
        XCTAssertNil(capture.enter())
        system.showResult = .failure
        XCTAssertNotNil(capture.restore())
        XCTAssertTrue(capture.needsRestore)
        XCTAssertNotNil(capture.enter())
        XCTAssertEqual(system.calls.filter { $0 == "hide" }.count, 1)
        system.showResult = .success
        XCTAssertNil(capture.restore())
        XCTAssertEqual(system.calls.suffix(2), ["show", "restore app"])
    }
}
