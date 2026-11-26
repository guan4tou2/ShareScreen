import XCTest

@testable import ShareScreenApp

final class ForegroundLeaseTests: XCTestCase {
    private final class Desktop {
        var calls: [String] = []
        var active = true, canActivate = true
        func lease() -> ForegroundLease {
            ForegroundLease(
                operations: .init(
                    rememberPrevious: {
                        self.calls.append("remember")
                        return { self.calls.append("previous app") }
                    },
                    hideWindows: {
                        self.calls.append("hide windows")
                        return { self.calls.append("windows behind") }
                    },
                    activate: {
                        self.calls.append("activate")
                        return self.canActivate
                    }, isActive: { self.active }))
        }
    }
    func testCaptureHidesManagementBeforeActivatingAndRestoresBehindOnce() {
        let desktop = Desktop()
        let lease = desktop.lease()
        XCTAssertTrue(lease.take())
        XCTAssertTrue(lease.take())
        XCTAssertEqual(desktop.calls, ["remember", "hide windows", "activate"])
        lease.restore()
        lease.restore()
        XCTAssertEqual(desktop.calls, ["remember", "hide windows", "activate", "windows behind", "previous app"])
        XCTAssertTrue(lease.take())
        lease.restore()
        XCTAssertEqual(desktop.calls.filter { $0 == "hide windows" }.count, 2)
    }
    func testFailedActivationImmediatelyRestoresVisibilityWithoutStealingFocus() {
        let desktop = Desktop()
        let lease = desktop.lease()
        desktop.canActivate = false
        XCTAssertFalse(lease.take())
        lease.restore()
        XCTAssertEqual(desktop.calls, ["remember", "hide windows", "activate", "windows behind"])
        desktop.canActivate = true
        XCTAssertTrue(lease.take())
        lease.restore()
        XCTAssertEqual(desktop.calls.suffix(2), ["windows behind", "previous app"])
    }
    func testExternalForegroundTakeoverDoesNotReactivateTheOriginalApp() {
        let desktop = Desktop()
        let lease = desktop.lease()
        XCTAssertTrue(lease.take())
        desktop.active = false
        lease.restore()
        XCTAssertEqual(desktop.calls.last, "windows behind")
        XCTAssertFalse(desktop.calls.contains("previous app"))
    }
}
