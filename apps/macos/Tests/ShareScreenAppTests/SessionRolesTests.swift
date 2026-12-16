import XCTest

@testable import ShareScreenApp

final class SessionRolesTests: XCTestCase {
    func testTextOnlyNeverPromptsForControlPermissions() throws {
        let raw = """
            {"state":"connected","monitors":[],"roles":{"send_input":false,"receive_input":false,
            "send_video":false,"receive_video":false,"text":true}}
            """
        let snapshot = try JSONDecoder().decode(SessionSnapshot.self, from: Data(raw.utf8))
        let roles = try XCTUnwrap(snapshot.roles)
        XCTAssertTrue(roles.textOnly)
        let readiness = SetupReadiness(
            paired: true, connection: "connected", arrangementReady: false, accessibility: false,
            controlling: false, videoPhase: "off")
        let view = WorkspacePresentation(
            readiness: readiness, remoteOwnership: false, hasIssue: false, textOnly: roles.textOnly)
        XCTAssertTrue(view.steps.isEmpty)
        XCTAssertEqual(view.headline, "僅剪貼簿連線")
    }

    func testOldConfigurationAndExplicitSelection() throws {
        var config = try JSONDecoder().decode(StoredConfigV1.self, from: Data(#"{"version":1}"#.utf8))
        XCTAssertNil(config.clipboardOnly)
        config.clipboardOnly = true
        let saved = try JSONEncoder().encode(config)
        XCTAssertEqual(try JSONDecoder().decode(StoredConfigV1.self, from: saved).clipboardOnly, true)
    }
}

extension SessionRolesTests {
    func testReverseControlUsesPrimaryKeysAndDisplaysOneTimeGrant() {
        XCTAssertEqual(ReverseInput.key(13), 36)
        XCTAssertEqual(ReverseInput.key(38), 126)
        XCTAssertEqual(ReverseInput.key(40), 125)
        XCTAssertEqual(ReverseInput.key(17), 59)
        XCTAssertNil(ReverseInput.key(255))
        let readiness = SetupReadiness(
            paired: true, connection: "connected", arrangementReady: false, accessibility: true,
            controlling: false, videoPhase: "off")
        let view = WorkspacePresentation(
            readiness: readiness, remoteOwnership: false, hasIssue: false, reverse: true)
        XCTAssertEqual(view.headline, "已允許 Windows 控制 Mac")
        XCTAssertTrue(view.steps.isEmpty)
    }
}
