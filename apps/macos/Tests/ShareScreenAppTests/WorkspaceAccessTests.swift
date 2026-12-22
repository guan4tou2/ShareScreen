import XCTest

@testable import ShareScreenApp

final class WorkspaceAccessTests: XCTestCase {
    func testTheChoiceIsSavedPerDeviceAndOldProfilesLoad() throws {
        let directory = NSTemporaryDirectory() + UUID().uuidString
        defer { try? FileManager.default.removeItem(atPath: directory) }
        let store = ConfigStore(directory: directory)
        let app = AppState(store: store, demoProvider: { "{}" })
        let first = String(repeating: "a", count: 64)
        let second = String(repeating: "b", count: 64)
        app.selectProfile(first, pairedNow: true)
        XCTAssertFalse(app.rememberWorkspaceAccess)
        app.setRememberedWorkspaceAccess(true)
        XCTAssertEqual(app.deviceProfiles[first]?.workspaceAccess, true)

        app.selectProfile(second, pairedNow: true)
        XCTAssertFalse(app.rememberWorkspaceAccess)
        app.selectProfile(first)
        XCTAssertTrue(app.rememberWorkspaceAccess)

        // A restart reads the choice back from disk.
        XCTAssertTrue(AppState(store: store, demoProvider: { "{}" }).rememberWorkspaceAccess)

        // Profiles saved before this setting existed have no key and load as "not allowed".
        var old = try XCTUnwrap(app.deviceProfiles[second])
        old.workspaceAccess = nil
        let json = try JSONEncoder().encode(old)
        XCTAssertFalse(String(decoding: json, as: UTF8.self).contains("workspaceAccess"))
        XCTAssertNil(try JSONDecoder().decode(DeviceProfile.self, from: json).workspaceAccess)
    }
}
