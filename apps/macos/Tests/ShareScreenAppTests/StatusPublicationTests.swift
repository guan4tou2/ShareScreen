import Combine
import XCTest

@testable import ShareScreenApp

final class StatusPublicationTests: XCTestCase {
    func testIdenticalConnectedPollsDoNotContinuouslyInvalidateTheWorkspace() {
        let app = RemoteLayoutTests().makeState()
        let snapshot = SessionSnapshot(state: "connected", error: nil, peer_fingerprint: "peer", monitors: [])
        app.updateConnection(snapshot)
        var updates = 0
        let token = app.objectWillChange.sink { updates += 1 }
        for _ in 0..<20 { app.updateConnection(snapshot) }
        XCTAssertEqual(updates, 0, "Identical 200 ms polls must not trigger full SwiftUI layout")
        withExtendedLifetime(token) {}
    }
    func testChangedPeerVersionStillPublishesAndUpdatesImmediately() {
        let app = RemoteLayoutTests().makeState()
        var snapshot = SessionSnapshot(state: "connected", error: nil, peer_fingerprint: "peer", monitors: [])
        app.updateConnection(snapshot)
        var updates = 0
        let token = app.objectWillChange.sink { updates += 1 }
        snapshot.peer_app_version = "0.6.0-dev"
        app.updateConnection(snapshot)
        XCTAssertEqual(app.peerAppVersion, "0.6.0-dev")
        XCTAssertEqual(updates, 1)
        withExtendedLifetime(token) {}
    }
}
