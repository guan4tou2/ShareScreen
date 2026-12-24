import XCTest

@testable import ShareScreenApp

final class BuildLabelTests: XCTestCase {
    func testCommitDayAndUncommittedChanges() {
        // 2026-12-24 12:00 UTC: the same day in every time zone from UTC−11 to UTC+11.
        XCTAssertEqual(BuildLabel.text("1798113600-9116e4fb6a51"), "建置 9116e4f，2026-12-24")
        XCTAssertEqual(
            BuildLabel.text("1798113600-9116e4fb6a51-d1798120000"), "建置 9116e4f，2026-12-24，含未提交變更")
        XCTAssertNil(BuildLabel.text(nil))
        XCTAssertNil(BuildLabel.text("dev"))
        XCTAssertNil(BuildLabel.text("1798113600-zzzzzzz"))
    }
}
