import XCTest

@testable import ShareScreenApp

final class DefaultLayoutTests: XCTestCase {
    let touching = AppState.Arrangement(blocks: [
        .init(id: "main", name: "Mac", x: 0, y: 0, width: 1800, height: 1125, ppi: 100, dell: false),
        .init(id: "win", name: "Windows", x: 1800, y: 0, width: 1920, height: 1080, ppi: 100, dell: false),
    ])

    func testFirstConnectionSavesTheDefaultPlacement() throws {
        let json = String(decoding: try JSONEncoder().encode(touching), as: UTF8.self)
        XCTAssertNil(AppState.validationError(json))
        XCTAssertTrue(AppState.appliesDefaultLayout(saved: nil, working: json, demo: false))
    }

    func testASavedArrangementDemoOrInvalidPlacementIsLeftForThePerson() throws {
        let json = String(decoding: try JSONEncoder().encode(touching), as: UTF8.self)
        XCTAssertFalse(AppState.appliesDefaultLayout(saved: json, working: json, demo: false))
        XCTAssertFalse(AppState.appliesDefaultLayout(saved: nil, working: json, demo: true))
        var far = touching.blocks
        far[1].x = 5000
        let apart = AppState.Arrangement(blocks: far)
        let gap = String(decoding: try JSONEncoder().encode(apart), as: UTF8.self)
        XCTAssertNotNil(AppState.validationError(gap))
        XCTAssertFalse(AppState.appliesDefaultLayout(saved: nil, working: gap, demo: false))
    }
}
