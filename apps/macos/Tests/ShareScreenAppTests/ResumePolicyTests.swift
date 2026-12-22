import XCTest

@testable import ShareScreenApp

final class ResumePolicyTests: XCTestCase {
    func testResumesOnlyWhenEveryConditionHolds() {
        func resumes(
            chosen: Bool = true, wasActive: Bool = true, offered: Bool = true, ready: Bool = true,
            idle: Bool = true, locked: Bool = false
        ) -> Bool {
            ResumePolicy.resumes(
                chosen: chosen, wasActive: wasActive, offered: offered, arrangementReady: ready, idle: idle,
                locked: locked)
        }
        XCTAssertTrue(resumes())
        XCTAssertFalse(resumes(chosen: false))
        XCTAssertFalse(resumes(wasActive: false))
        XCTAssertFalse(resumes(offered: false))
        XCTAssertFalse(resumes(ready: false))
        XCTAssertFalse(resumes(idle: false))
        XCTAssertFalse(resumes(locked: true))
    }

    func testTheChoiceIsSavedAndAManualDisconnectForgetsTheIntent() {
        let directory = NSTemporaryDirectory() + UUID().uuidString
        defer { try? FileManager.default.removeItem(atPath: directory) }
        let store = ConfigStore(directory: directory)
        let app = AppState(store: store, demoProvider: { "{}" })
        app.resumeControlAutomatically = true
        app.saveConnectionSettings()
        XCTAssertTrue(AppState(store: store, demoProvider: { "{}" }).resumeControlAutomatically)
        app.resumeAfterDrop = true
        app.disconnect()
        XCTAssertFalse(app.resumeAfterDrop)
    }
}
