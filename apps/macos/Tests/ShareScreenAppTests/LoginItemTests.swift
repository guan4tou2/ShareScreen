import ServiceManagement
import XCTest

@testable import ShareScreenApp

final class LoginItemTests: XCTestCase {
    func testEverySystemStatusHasAStateAndAHint() {
        XCTAssertEqual(LoginItem.state(.enabled, installed: true), .on)
        XCTAssertEqual(LoginItem.state(.notRegistered, installed: true), .off)
        XCTAssertEqual(LoginItem.state(.requiresApproval, installed: true), .needsApproval)
        XCTAssertEqual(LoginItem.state(.notFound, installed: false), .unavailable)
        // Never registered yet: the installed app reports notFound but can be turned on.
        XCTAssertEqual(LoginItem.state(.notFound, installed: true), .off)
        for state in [LoginItem.State.on, .off, .needsApproval, .unavailable] {
            XCTAssertFalse(LoginItem.hint(state).isEmpty)
        }
        XCTAssertTrue(LoginItem.hint(.needsApproval).contains("登入項目"))
    }
}
