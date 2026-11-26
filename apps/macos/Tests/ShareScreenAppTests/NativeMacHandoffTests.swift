import XCTest

@testable import ShareScreenApp

final class NativeMacHandoffTests: XCTestCase {
    private let blocks: [AppState.Block] = [
        .init(id: "main", name: "Mac", x: 4463, y: 0, width: 1800, height: 1125, ppi: 100, dell: false),
        .init(id: "win", name: "Windows", x: 2927, y: 0, width: 1536, height: 864, ppi: 125, dell: false),
        .init(id: "extension", name: "Extension", x: 3507, y: -1080, width: 1920, height: 1080, ppi: 100, dell: true),
    ]
    private func router() throws -> NativeInputRouter {
        let data = try JSONSerialization.data(withJSONObject: [
            "blocks": blocks.map {
                [
                    "id": $0.id, "name": $0.name, "x": $0.x, "y": $0.y, "width": $0.width, "height": $0.height,
                    "ppi": $0.ppi, "dell": $0.dell,
                ] as [String: Any]
            }
        ])
        return try NativeInputRouter(layout: String(decoding: data, as: UTF8.self), ids: blocks.map(\.id))
    }
    private func surfaces(_ origin: Double) -> [String: CGRect] {
        [
            "main": CGRect(x: 0, y: 0, width: 1800, height: 1125),
            "extension": CGRect(x: origin, y: 0, width: 1920, height: 1080),
        ]
    }
    private func step(_ motion: NativeSurfaceMapping.Motion, dx: Int64, dy: Int64) throws -> NativeInputRouter.Step {
        try XCTUnwrap(
            try router().step(
                x: Int64(motion.point.x), y: Int64(motion.point.y),
                dx: motion.edgeX
                    ? NativeSurfaceMapping.logicalDelta(dx, logical: motion.block.width, native: motion.bounds.width)
                    : 0,
                dy: motion.edgeY
                    ? NativeSurfaceMapping.logicalDelta(dy, logical: motion.block.height, native: motion.bounds.height)
                    : 0))
    }
    func testFreshExtensionPositionSurvivesBothSmallAndWarpLikeRelativeDeltas() throws {
        // macOS can relocate the virtual native display. Neither native origin
        // nor a relative-event warp echo may change an interior logical point.
        for origin in [1800.0, 5896.0] {
            for (dx, dy): (Int64, Int64) in [(2, -4), (2758, 1071), (-6000, -1000)] {
                let motion = try XCTUnwrap(
                    NativeSurfaceMapping.motion(
                        at: CGPoint(x: origin + 1658, y: 1071), dx: dx, dy: dy, surfaces: surfaces(origin),
                        blocks: blocks, preferred: "extension"))
                XCTAssertFalse(motion.edgeX)
                XCTAssertFalse(motion.edgeY)
                let result = try step(motion, dx: dx, dy: dy)
                XCTAssertEqual(result.id, "extension")
                XCTAssertEqual(result.x, 5165)
                XCTAssertEqual(result.y, -9)
            }
        }
    }
    func testSavedUpperSharedEdgeEntersExtensionAndRejectsTheUnsharedPart() throws {
        let motion = try XCTUnwrap(
            NativeSurfaceMapping.motion(
                at: CGPoint(x: 700, y: 0), dx: 0, dy: -5, surfaces: surfaces(5896), blocks: blocks, preferred: "main"))
        let result = try step(motion, dx: 0, dy: -5)
        XCTAssertEqual(result.id, "extension")
        let native = NativeSurfaceMapping.nativePoint(
            CGPoint(x: Double(result.x), y: Double(result.y)), block: blocks[2], bounds: surfaces(5896)["extension"]!)
        XCTAssertEqual(native, CGPoint(x: 7552, y: 1075))
        let gap = try XCTUnwrap(
            NativeSurfaceMapping.motion(
                at: CGPoint(x: 1500, y: 0), dx: 0, dy: -5, surfaces: surfaces(5896), blocks: blocks, preferred: "main"))
        XCTAssertEqual(try step(gap, dx: 0, dy: -5).id, "main")
    }
    func testQueuedOldMainPositionCannotOverwriteANewMacToExtensionHandoff() throws {
        let old = try XCTUnwrap(
            NativeSurfaceMapping.motion(
                at: CGPoint(x: 700, y: 0), dx: 2, dy: -4, surfaces: surfaces(5896), blocks: blocks,
                preferred: "extension"))
        XCTAssertNotEqual(old.point, CGPoint(x: 5165, y: -9), "An old location would jump away from the fresh arrival")
        var barrier = PointerHandoffBarrier()
        barrier.positioned(at: 100)
        XCTAssertTrue(barrier.discards(99))
        XCTAssertTrue(barrier.discards(100))
        XCTAssertFalse(barrier.discards(101), "Deliberate movement is accepted immediately")
    }
    func testNativeWindowDragCrossesToMacSurfacesAndInteriorMotionStaysPut() throws {
        let crossing = NativeSurfaceMapping.dragDestination(
            source: blocks[0], point: CGPoint(x: 5163, y: -1), dx: 0, dy: -4, blocks: blocks,
            nativeIDs: ["main", "extension"])
        XCTAssertEqual(crossing?.id, "extension")
        let back = NativeSurfaceMapping.dragDestination(
            source: blocks[2], point: CGPoint(x: 5163, y: 0), dx: 0, dy: 4, blocks: blocks,
            nativeIDs: ["main", "extension"])
        XCTAssertEqual(back?.id, "main")
        let interior = try XCTUnwrap(
            NativeSurfaceMapping.motion(
                at: CGPoint(x: 6896, y: 500), dx: 12, dy: 4, surfaces: surfaces(5896), blocks: blocks,
                preferred: "extension"))
        XCTAssertFalse(interior.edgeX)
        XCTAssertFalse(interior.edgeY)
        XCTAssertEqual(try step(interior, dx: 12, dy: 4).id, "extension")
        XCTAssertFalse(NativeSurfaceMapping.preservesMacDrag(type: .mouseMoved, leftHeld: true))
    }
    func testWindowsReturnAndItsFirstNativeMoveRemainInsideMac() throws {
        let router = try router()
        let back = try XCTUnwrap(router.step(x: 4462, y: 500, dx: 1, dy: 0))
        XCTAssertEqual(back.id, "main")
        let landed = NativeSurfaceMapping.arrivalPoint(
            from: CGPoint(x: 4462, y: 500), to: CGPoint(x: Double(back.x), y: Double(back.y)), block: blocks[0])
        let native = NativeSurfaceMapping.nativePoint(landed, block: blocks[0], bounds: surfaces(5896)["main"]!)
        let next = try XCTUnwrap(
            NativeSurfaceMapping.motion(
                at: native, dx: -5000, dy: 1000, surfaces: surfaces(5896), blocks: blocks, preferred: "main"))
        XCTAssertFalse(next.edgeX)
        XCTAssertFalse(next.edgeY)
        XCTAssertEqual(try step(next, dx: -5000, dy: 1000).id, "main")
        XCTAssertEqual(router.step(x: 4000, y: 0, dx: 0, dy: -10)?.id, "extension")
        XCTAssertEqual(router.step(x: 4000, y: -1, dx: 0, dy: 10)?.id, "win")
    }
}
