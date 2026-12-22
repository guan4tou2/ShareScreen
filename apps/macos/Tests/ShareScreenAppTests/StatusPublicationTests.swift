import Combine
import XCTest

@testable import ShareScreenApp

final class StatusPublicationTests: XCTestCase {
    func testIdenticalConnectedPollsDoNotContinuouslyInvalidateTheWorkspace() {
        let app = RemoteLayoutTests().makeState()
        let snapshot = SessionSnapshot(state: "connected", error: nil, peer_fingerprint: "peer", monitors: [])
            .fromSameRelease
        app.updateConnection(snapshot)
        var updates = 0
        let token = app.objectWillChange.sink { updates += 1 }
        for _ in 0..<20 { app.updateConnection(snapshot) }
        XCTAssertEqual(updates, 0, "Identical 200 ms polls must not trigger full SwiftUI layout")
        withExtendedLifetime(token) {}
    }
    func testAPeerOnAnotherReleaseIsDisconnectedWithBothVersions() {
        let app = RemoteLayoutTests().makeState()
        var snapshot = SessionSnapshot(state: "connected", error: nil, peer_fingerprint: "peer", monitors: [])
            .fromSameRelease
        app.updateConnection(snapshot)
        XCTAssertEqual(app.peerAppVersion, StreamProfile.release)
        snapshot.peer_app_version = "0.6.0"
        app.updateConnection(snapshot)
        XCTAssertEqual(app.connectionState, "disconnected")
        XCTAssertNil(app.peerAppVersion)
        XCTAssertTrue(app.connectionMessage.contains("0.6.0"))
        XCTAssertTrue(app.connectionMessage.contains(StreamProfile.release.replacingOccurrences(of: "-dev", with: "")))
    }
}
