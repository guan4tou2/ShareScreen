import XCTest

@testable import ShareScreenApp

final class DeskEdgeTests: XCTestCase {
    func block(_ id: String, _ x: Int64, _ y: Int64) -> AppState.Block {
        .init(id: id, name: id, x: x, y: y, width: 100, height: 100, ppi: 96, dell: false)
    }
    let monitors = ["win": RemoteMonitor(id: "win", name: "Win", x: 0, y: 0, width: 200, height: 200, scale: 200)]
    func testSharedLeftEdgeHasNoGapAtMacAndDellSeam() {
        let blocks = [block("mac", 0, 0), block("dell", 0, -100), block("win", 100, -50)]
        let edges = DeskEdge.edges(blocks, monitors: monitors, surfaces: ["mac", "dell"])
        XCTAssertEqual(edges.count, 2)
        guard edges.count == 2 else { return }
        XCTAssertEqual(edges[0].entry(100), CGPoint(x: 93, y: 0))
        XCTAssertEqual(edges[1].entry(99), CGPoint(x: 93, y: -1))
        XCTAssertNil(edges[1].entry(100))
        XCTAssertNil(edges[0].entry(99))
        XCTAssertNil(edges[0].entry(200))
    }
    func testAllSidesAndDiagonal() {
        let blocks = [
            block("win", 0, 0), block("l", -100, 0), block("r", 100, 0), block("t", 0, -100), block("b", 0, 100),
            block("corner", 100, 100),
        ]
        let edges = DeskEdge.edges(blocks, monitors: monitors, surfaces: Set(blocks.dropFirst().map { $0.id }))
        XCTAssertEqual(edges.map { $0.side }, [0, 1, 2, 3])
        XCTAssertEqual(
            edges.compactMap { $0.entry(100) },
            [CGPoint(x: -7, y: 50), CGPoint(x: 106, y: 50), CGPoint(x: 50, y: -7), CGPoint(x: 50, y: 106)])
    }
}

extension DeskEdgeTests {
    func testModePointerFollowsPhysicalDellAcrossBothOwners() throws {
        let mac = block("mac", 0, 0)
        let dell = block("dell", 0, -100)
        let rect = CGRect(x: -200, y: -200, width: 201, height: 201)
        let a = try XCTUnwrap(
            ModePointer.capture(
                blocks: [mac, dell], surfaces: ["dell": rect], remote: false, location: CGPoint(x: -100, y: -100),
                peer: "a", layout: "l"))
        XCTAssertEqual(a.id, "dell")
        let b = try XCTUnwrap(
            ModePointer.capture(
                blocks: [mac, dell], surfaces: ["mac": CGRect(x: 0, y: 0, width: 100, height: 100)], remote: true,
                location: a.position, peer: "a", layout: "l"))
        XCTAssertEqual(b.id, "dell")
        XCTAssertEqual(
            NativeSurfaceMapping.nativePoint(b.position, block: dell, bounds: rect), CGPoint(x: -100, y: -100))
        XCTAssertNil(
            ModePointer.capture(
                blocks: [mac, dell], surfaces: [:], remote: false, location: .zero, peer: "a", layout: "l"))
    }
}
