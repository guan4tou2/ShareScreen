import XCTest

@testable import ShareScreenApp

final class ArrangementGapsTests: XCTestCase {
    let blocks: [AppState.Block] = [
        .init(id: "main", name: "Mac", x: 1127, y: 0, width: 1800, height: 1125, ppi: 100, dell: false),
        .init(id: "win", name: "Windows", x: 2939, y: 0, width: 1536, height: 864, ppi: 125, dell: false),
        .init(id: "top", name: "Dell", x: 2038, y: -1080, width: 1920, height: 1080, ppi: 100, dell: true),
    ]
    func testActualLayoutHasOneHiddenSideGap() throws {
        let gaps = ArrangementGaps.nearby(blocks, anchor: "main")
        let gap = try XCTUnwrap(gaps.first)
        XCTAssertEqual(gaps.count, 1)
        XCTAssertEqual(gap.distance, 12)
        XCTAssertEqual(gap.movingID, "win")
        XCTAssertEqual(gap.dx, -12)
        XCTAssertEqual(gap.dy, 0)
        let reversed = try XCTUnwrap(ArrangementGaps.nearby(blocks, anchor: "win").first)
        XCTAssertEqual(reversed.movingID, "main")
        XCTAssertEqual(reversed.dx, 12)
    }
    func testGapFixPreservesAnchorAndUpperContactWithoutCommittingUntilApply() throws {
        let directory = NSTemporaryDirectory() + UUID().uuidString
        defer { try? FileManager.default.removeItem(atPath: directory) }
        var store = ConfigStore(directory: directory)
        var config = StoredConfigV1()
        config.layout = String(decoding: try JSONEncoder().encode(AppState.Arrangement(blocks: blocks)), as: UTF8.self)
        try store.save(config)
        let app = AppState(store: store, demoProvider: { "{}" })
        app.closeGap(try XCTUnwrap(app.nearGaps.first))
        XCTAssertEqual(app.blocks[1].x, 2927)
        XCTAssertEqual(app.blocks[0], blocks[0])
        XCTAssertEqual(app.blocks[2], blocks[2])
        XCTAssertEqual(app.layout.baseline, config.layout)
        XCTAssertTrue(app.nearGaps.isEmpty)
        app.apply()
        let restored = AppState(store: store, demoProvider: { "{}" })
        XCTAssertEqual(restored.blocks[1].x, 2927)
        XCTAssertTrue(restored.nearGaps.isEmpty)
    }
    func testTouchingEdgesCornersAndDistantGapsDoNotProduceFalseHints() {
        var adjusted = blocks
        adjusted[1].x = 2927
        XCTAssertTrue(ArrangementGaps.nearby(adjusted, anchor: "main").isEmpty)
        adjusted[1].x = 3300
        XCTAssertTrue(ArrangementGaps.nearby(adjusted, anchor: "main").isEmpty)
        adjusted[1].x = 2939
        adjusted[1].y = 1125
        XCTAssertTrue(ArrangementGaps.nearby(adjusted, anchor: "main").isEmpty)
    }
    func testFloatingButtonSitsInTheMiddleOfTheGap() throws {
        let gap = try XCTUnwrap(ArrangementGaps.nearby(blocks, anchor: "main").first)
        let mid = try XCTUnwrap(ArrangementGaps.midpoint(gap, in: blocks))
        // Between the Mac's right edge (2927) and Windows' left edge (2939), along their shared rows.
        XCTAssertEqual(mid.x, 2933)
        XCTAssertEqual(mid.y, 432)
        let missing = ArrangementGaps.Gap(
            id: "x", firstID: "main", secondID: "gone", movingID: "gone", distance: 1, dx: 0, dy: 0)
        XCTAssertNil(ArrangementGaps.midpoint(missing, in: blocks))
    }
}
