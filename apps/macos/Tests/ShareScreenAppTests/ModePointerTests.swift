import XCTest

@testable import ShareScreenApp

final class ModePointerTests: XCTestCase {
    func block(_ id: String, _ x: Int64, _ y: Int64) -> AppState.Block {
        .init(id: id, name: id, x: x, y: y, width: 100, height: 100, ppi: 96, dell: false)
    }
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
