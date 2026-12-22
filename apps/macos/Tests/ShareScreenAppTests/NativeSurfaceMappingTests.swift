import ShareScreenFFI
import XCTest

@testable import ShareScreenApp

final class NativeSurfaceMappingTests: XCTestCase {
    let surfaces: [String: CGRect] = [
        "main": CGRect(x: 0, y: 0, width: 1800, height: 1125),
        "receiver": CGRect(x: 5896, y: 0, width: 1920, height: 1080),
    ]
    func testClosedEdgesAndFractionalFringeRemainOnTheirSource() {
        XCTAssertEqual(
            NativeSurfaceMapping.source(at: CGPoint(x: 1800, y: 500), surfaces: surfaces, preferred: "main")?.id, "main"
        )
        XCTAssertEqual(
            NativeSurfaceMapping.source(at: CGPoint(x: 5895.5, y: 500), surfaces: surfaces, preferred: "receiver")?.id,
            "receiver")
        XCTAssertEqual(
            NativeSurfaceMapping.source(at: CGPoint(x: 7816, y: 1080), surfaces: surfaces, preferred: nil)?.id,
            "receiver")
    }
    func testNativeGapsAndInvalidCoordinatesCannotAcquireAnySurface() {
        XCTAssertNil(NativeSurfaceMapping.source(at: CGPoint(x: 3000, y: 500), surfaces: surfaces, preferred: "main"))
        XCTAssertNil(
            NativeSurfaceMapping.source(at: CGPoint(x: 5894, y: 500), surfaces: surfaces, preferred: "receiver"))
        XCTAssertNil(NativeSurfaceMapping.source(at: CGPoint(x: Double.nan, y: 0), surfaces: surfaces, preferred: nil))
    }
    func testOuterPixelMapsInsideLogicalRectBeforeCrossing() {
        let block = AppState.Block(
            id: "main", name: "main", x: 0, y: 0, width: 1800, height: 1125, ppi: 100, dell: false)
        let mapped = NativeSurfaceMapping.logicalPoint(
            CGPoint(x: 1800, y: 1125), block: block, bounds: surfaces["main"]!)
        XCTAssertEqual(mapped, CGPoint(x: 1799, y: 1124))
        let receiver = AppState.Block(
            id: "receiver", name: "receiver", x: 3336, y: 0, width: 1280, height: 720, ppi: 150, dell: true)
        XCTAssertEqual(
            NativeSurfaceMapping.logicalPoint(
                CGPoint(x: 5895.5, y: 500), block: receiver, bounds: surfaces["receiver"]!
            ).x, 3336)
        XCTAssertEqual(
            NativeSurfaceMapping.logicalPoint(
                CGPoint(x: 7816, y: 1080), block: receiver, bounds: surfaces["receiver"]!), CGPoint(x: 4615, y: 719))
    }
    func testMixedDpiMotionPreservesDirectionAtBoundary() {
        XCTAssertEqual(NativeSurfaceMapping.logicalDelta(1, logical: 1280, native: 1920), 1)
        XCTAssertEqual(NativeSurfaceMapping.logicalDelta(-1, logical: 1280, native: 1920), -1)
        XCTAssertEqual(NativeSurfaceMapping.logicalDelta(12, logical: 1280, native: 1920), 8)
        XCTAssertEqual(NativeSurfaceMapping.logicalDelta(0, logical: 1280, native: 1920), 0)
    }
    func testOrdinaryMotionIsNeverTreatedAsWindowDragging() {
        XCTAssertFalse(NativeSurfaceMapping.preservesMacDrag(type: .mouseMoved, leftHeld: true))
        XCTAssertFalse(NativeSurfaceMapping.preservesMacDrag(type: .rightMouseDragged, leftHeld: true))
        XCTAssertFalse(NativeSurfaceMapping.preservesMacDrag(type: .leftMouseDragged, leftHeld: false))
        XCTAssertTrue(NativeSurfaceMapping.preservesMacDrag(type: .leftMouseDragged, leftHeld: true))
    }
    func testTouchingPhysicalDisplaysPreferExistingOwnerForEdgeRouting() {
        let adjacent = [
            "first": CGRect(x: -100, y: 0, width: 100, height: 100),
            "second": CGRect(x: 0, y: 0, width: 100, height: 100),
        ]
        XCTAssertEqual(
            NativeSurfaceMapping.source(at: CGPoint(x: 0, y: 50), surfaces: adjacent, preferred: "first")?.id, "first")
        XCTAssertEqual(
            NativeSurfaceMapping.source(at: CGPoint(x: 2, y: 50), surfaces: adjacent, preferred: "first")?.id, "second")
    }
    private var arrangement: [AppState.Block] {
        [
            .init(id: "main", name: "Mac", x: 0, y: 0, width: 1800, height: 1125, ppi: 100, dell: false),
            .init(id: "laptop", name: "Windows", x: 1800, y: 0, width: 1536, height: 864, ppi: 125, dell: false),
            .init(
                id: "receiver", name: "Mac extension", x: 3336, y: 0, width: 1920, height: 1080, ppi: 100, dell: true),
        ]
    }
    private func route(_ motion: NativeSurfaceMapping.Motion, dx: Int64, dy: Int64 = 0) throws -> [String: Any] {
        let blocks = arrangement.map {
            [
                "id": $0.id, "name": $0.name, "x": $0.x, "y": $0.y, "width": $0.width, "height": $0.height,
                "ppi": $0.ppi, "dell": $0.dell,
            ] as [String: Any]
        }
        let data = try JSONSerialization.data(withJSONObject: [
            "layout": ["blocks": blocks], "from_x": Int64(motion.point.x), "from_y": Int64(motion.point.y),
            "dx": motion.edgeX ? dx : 0, "dy": motion.edgeY ? dy : 0,
        ])
        let result = String(decoding: data, as: UTF8.self).withCString { withFFI(ss_input_route_step($0)) }
        let response = try XCTUnwrap(JSONSerialization.jsonObject(with: Data(result.utf8)) as? [String: Any])
        XCTAssertEqual(response["ok"] as? Bool, true)
        return try XCTUnwrap(response["step"] as? [String: Any])
    }
    func testQuartzAdjacentDisplayCrossingsEnterIntermediateWindowsInBothDirections() throws {
        let adjacent = ["main": surfaces["main"]!, "receiver": CGRect(x: 1800, y: 0, width: 1920, height: 1080)]
        // Reproduce the old pipeline's mistaken source on both native transitions.
        XCTAssertEqual(
            NativeSurfaceMapping.source(at: CGPoint(x: 1808, y: 500), surfaces: adjacent, preferred: "main")?.id,
            "receiver")
        XCTAssertEqual(
            NativeSurfaceMapping.source(at: CGPoint(x: 1790, y: 500), surfaces: adjacent, preferred: "receiver")?.id,
            "main")
        let out = try XCTUnwrap(
            NativeSurfaceMapping.motion(
                at: CGPoint(x: 1808, y: 500), dx: 12, dy: 0, surfaces: adjacent, blocks: arrangement, preferred: "main")
        )
        XCTAssertEqual(out.block.id, "main")
        XCTAssertTrue(out.nativeCrossing)
        XCTAssertEqual(try route(out, dx: 12)["id"] as? String, "laptop")
        let back = try XCTUnwrap(
            NativeSurfaceMapping.motion(
                at: CGPoint(x: 1790, y: 500), dx: -12, dy: 0, surfaces: adjacent, blocks: arrangement,
                preferred: "receiver"))
        XCTAssertEqual(back.block.id, "receiver")
        XCTAssertTrue(back.nativeCrossing)
        XCTAssertEqual(try route(back, dx: -12)["id"] as? String, "laptop")
    }
    func testNativeCrossingBelowSharedEdgeStaysOnLogicalOwnerAndRequiresCorrection() throws {
        let adjacent = ["main": surfaces["main"]!, "receiver": CGRect(x: 1800, y: 0, width: 1920, height: 1080)]
        let motion = try XCTUnwrap(
            NativeSurfaceMapping.motion(
                at: CGPoint(x: 1810, y: 1000), dx: 12, dy: 0, surfaces: adjacent, blocks: arrangement, preferred: "main"
            ))
        XCTAssertTrue(motion.nativeCrossing)
        XCTAssertEqual(try route(motion, dx: 12)["id"] as? String, "main")
        XCTAssertEqual(
            NativeSurfaceMapping.nativePoint(motion.point, block: motion.block, bounds: motion.bounds),
            CGPoint(x: 1799, y: 1000))
    }
    func testSourceInitializationAndOrdinaryInteriorMotionDoNotCross() throws {
        let start = try XCTUnwrap(
            NativeSurfaceMapping.motion(
                at: CGPoint(x: 6000, y: 500), dx: 3, dy: 0, surfaces: surfaces, blocks: arrangement, preferred: nil))
        XCTAssertEqual(start.block.id, "receiver")
        XCTAssertFalse(start.nativeCrossing)
        XCTAssertFalse(start.edgeX)
        XCTAssertEqual(try route(start, dx: 3)["id"] as? String, "receiver")
    }
    func testWindowsReturnLandsInsideCrossedEdgeWithoutMovingPerpendicularAxis() {
        let main = arrangement[0]
        let receiver = arrangement[2]
        XCTAssertEqual(
            NativeSurfaceMapping.arrivalPoint(
                from: CGPoint(x: 1800, y: 500), to: CGPoint(x: 1799, y: 500), block: main), CGPoint(x: 1791, y: 500))
        XCTAssertEqual(
            NativeSurfaceMapping.arrivalPoint(
                from: CGPoint(x: 3335, y: 500), to: CGPoint(x: 3336, y: 500), block: receiver), CGPoint(x: 3344, y: 500)
        )
        XCTAssertEqual(
            NativeSurfaceMapping.arrivalPoint(
                from: CGPoint(x: 1800, y: 500), to: CGPoint(x: 1770, y: 500), block: main), CGPoint(x: 1770, y: 500))
        XCTAssertEqual(
            NativeSurfaceMapping.arrivalPoint(from: CGPoint(x: 500, y: -1), to: CGPoint(x: 500, y: 0), block: main),
            CGPoint(x: 500, y: 8))
        XCTAssertEqual(
            NativeSurfaceMapping.arrivalPoint(
                from: CGPoint(x: 500, y: 1125), to: CGPoint(x: 500, y: 1124), block: main), CGPoint(x: 500, y: 1116))
    }
    func testReturnMarginFitsSmallScreensAndAllowsDeliberateRecrossing() throws {
        let tiny = AppState.Block(id: "tiny", name: "tiny", x: -3, y: -3, width: 3, height: 3, ppi: 100, dell: false)
        XCTAssertEqual(
            NativeSurfaceMapping.arrivalPoint(from: CGPoint(x: 0, y: -2), to: CGPoint(x: -1, y: -2), block: tiny),
            CGPoint(x: -2, y: -2))
        let landing = NativeSurfaceMapping.arrivalPoint(
            from: CGPoint(x: 1800, y: 500), to: CGPoint(x: 1799, y: 500), block: arrangement[0])
        let motion = try XCTUnwrap(
            NativeSurfaceMapping.motion(
                at: CGPoint(x: 1799, y: landing.y), dx: 12, dy: 0, surfaces: surfaces, blocks: arrangement,
                preferred: "main"))
        XCTAssertEqual(try route(motion, dx: 12)["id"] as? String, "laptop")
    }
}
