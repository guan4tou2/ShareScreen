import XCTest

@testable import ShareScreenApp

final class VirtualDisplayRegistrationTests: XCTestCase {
    typealias Status = VirtualDisplayRegistration.Status
    func testDelayedRegistryMetadataCanSettleWithoutCapturingEarly() async throws {
        var observations = 0
        var waits = 0
        let ready = try await VirtualDisplayRegistration.wait(
            for: 7, original: [1, 3], current: { true },
            observe: {
                observations += 1
                return Status(present: observations >= 3, active: observations >= 3, builtIn: observations < 3, main: 1)
            }, delay: { waits += 1 })
        XCTAssertTrue(ready)
        XCTAssertEqual(observations, 3)
        XCTAssertEqual(waits, 2)
    }
    func testExistingOrMissingIdentityNeverReachesCaptureReadiness() async throws {
        for id: UInt32 in [0, 1, 3] {
            let ready = try await VirtualDisplayRegistration.wait(
                for: id, original: [1, 3], current: { true },
                observe: {
                    XCTFail("Existing identity must be rejected before observing")
                    return Status(present: true, active: true, builtIn: false, main: 9)
                },
                delay: { XCTFail("Existing identity must not wait") })
            XCTAssertFalse(ready)
        }
        XCTAssertFalse(VirtualDisplayRegistration.isNew(7, original: []))
    }
    func testMainBuiltInAbsentAndInactiveDisplaysTimeoutWithBoundedWait() async throws {
        for status in [
            Status(present: true, active: true, builtIn: false, main: 7),
            Status(present: true, active: true, builtIn: true, main: 1),
            Status(present: false, active: true, builtIn: false, main: 1),
            Status(present: true, active: false, builtIn: false, main: 1),
        ] {
            var observations = 0
            var waits = 0
            let ready = try await VirtualDisplayRegistration.wait(
                for: 7, original: [1], current: { true },
                observe: {
                    observations += 1
                    return status
                }, delay: { waits += 1 })
            XCTAssertFalse(ready)
            XCTAssertEqual(observations, 40)
            XCTAssertEqual(waits, 39)
        }
    }
    func testCancelledLifetimeCannotAcceptLaterRegistration() async throws {
        var current = true
        var observations = 0
        do {
            _ = try await VirtualDisplayRegistration.wait(
                for: 7, original: [1], current: { current },
                observe: {
                    observations += 1
                    return Status(present: false, active: false, builtIn: true, main: 1)
                }, delay: { current = false })
            XCTFail("Cancelled lifetime must throw")
        } catch is CancellationError {} catch { XCTFail("Unexpected error \(error)") }
        XCTAssertEqual(observations, 1)
    }
}
