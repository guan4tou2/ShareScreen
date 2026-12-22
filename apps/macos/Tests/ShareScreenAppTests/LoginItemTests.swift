import ServiceManagement
import XCTest

@testable import ShareScreenApp

final class LoginItemTests: XCTestCase {
    func testEverySystemStatusHasAStateAndAHint() {
        XCTAssertEqual(LoginItem.state(.enabled), .on)
        XCTAssertEqual(LoginItem.state(.notRegistered), .off)
        XCTAssertEqual(LoginItem.state(.requiresApproval), .needsApproval)
        XCTAssertEqual(LoginItem.state(.notFound), .unavailable)
        for state in [LoginItem.State.on, .off, .needsApproval, .unavailable] {
            XCTAssertFalse(LoginItem.hint(state).isEmpty)
        }
        XCTAssertTrue(LoginItem.hint(.needsApproval).contains("登入項目"))
    }
}
