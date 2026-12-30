import XCTest

@testable import ShareScreenApp

final class SessionRolesTests: XCTestCase {
    /// A 0.14 peer can still open a clipboard-only connection; this Mac no longer asks for one.
    func testAnOlderPeersClipboardOnlyConnectionNeverPromptsForControl() throws {
        let raw = """
            {"state":"connected","monitors":[],"roles":{"send_input":false,"receive_input":false,
            "send_video":false,"receive_video":false,"text":true}}
            """
        let snapshot = try JSONDecoder().decode(SessionSnapshot.self, from: Data(raw.utf8))
        let roles = try XCTUnwrap(snapshot.roles)
        XCTAssertTrue(roles.textOnly)
        let readiness = SetupReadiness(
            paired: true, connection: .connected, arrangementReady: false, accessibility: false,
            controlling: false, videoPhase: .off)
        let view = WorkspacePresentation(
            readiness: readiness, remoteOwnership: false, hasIssue: false, peerClipboardOnly: roles.textOnly)
        XCTAssertTrue(view.steps.isEmpty)
        XCTAssertEqual(view.headline, "對方只開放剪貼簿")
    }

    func testASavedClipboardOnlyChoiceIsIgnored() throws {
        let config = try JSONDecoder().decode(
            StoredConfigV1.self,
            from: Data(#"{"version":1,"clipboard_only":true,"last_address":"10.0.0.2:53001"}"#.utf8))
        XCTAssertEqual(config.lastAddress, "10.0.0.2:53001")
        let saved = String(decoding: try JSONEncoder().encode(config), as: UTF8.self)
        XCTAssertFalse(saved.contains("clipboard_only"))
    }
}

extension SessionRolesTests {
    func testReceivedKeysUsePrimaryKeys() {
        XCTAssertEqual(ReverseInput.key(13), 36)
        XCTAssertEqual(ReverseInput.key(38), 126)
        XCTAssertEqual(ReverseInput.key(40), 125)
        XCTAssertEqual(ReverseInput.key(17), 59)
        XCTAssertNil(ReverseInput.key(255))
    }
}
