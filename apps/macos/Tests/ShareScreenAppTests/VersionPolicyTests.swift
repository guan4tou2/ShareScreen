import XCTest

@testable import ShareScreenApp

final class VersionPolicyTests: XCTestCase {
    let local = AppRelease("0.14.10")

    func testTheSameReleaseConnects() {
        XCTAssertNil(VersionPolicy.mismatch(peer: "0.14.10", local: local))
        XCTAssertNil(VersionPolicy.mismatch(peer: "0.14.10-dev", local: local))
    }

    func testAnotherOrUnknownReleaseNamesBothVersions() throws {
        let older = try XCTUnwrap(VersionPolicy.mismatch(peer: "0.14.8", local: local))
        XCTAssertTrue(older.contains("0.14.10") && older.contains("0.14.8"))
        XCTAssertNotNil(VersionPolicy.mismatch(peer: "0.15.0", local: local))
        XCTAssertNotNil(VersionPolicy.mismatch(peer: nil, local: local))
    }

    func testThisBuildKnowsItsOwnRelease() {
        XCTAssertNotNil(VersionPolicy.local)
    }

    func testAMismatchOffersToCheckForUpdates() throws {
        for peer in ["0.14.8", nil] {
            let message = try XCTUnwrap(VersionPolicy.mismatch(peer: peer, local: local))
            XCTAssertEqual(WorkspaceIssue.explain(message)?.action, .checkUpdates)
        }
    }
}
