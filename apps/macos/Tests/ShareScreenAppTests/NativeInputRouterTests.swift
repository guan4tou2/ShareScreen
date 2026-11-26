import XCTest

@testable import ShareScreenApp

final class NativeInputRouterTests: XCTestCase {
    let layout = """
        {"blocks":[{"id":"main","name":"Mac","x":0,"y":0,"width":1800,"height":1125,"ppi":100,"dell":false},{"id":"laptop","name":"Windows","x":1800,"y":0,"width":1536,"height":864,"ppi":125,"dell":false},{"id":"receiver","name":"extension","x":3336,"y":0,"width":1920,"height":1080,"ppi":100,"dell":true}]}
        """
    func testPreparedRouterRepeatedlyCrossesBothDirections() throws {
        let router = try NativeInputRouter(layout: layout, ids: ["main", "laptop", "receiver"])
        for _ in 0..<50 {
            XCTAssertEqual(
                router.step(x: 1799, y: 500, dx: 4, dy: 0), .init(id: "laptop", x: 1803, y: 500, localX: 3, localY: 500)
            )
            XCTAssertEqual(
                router.step(x: 3336, y: 500, dx: -4, dy: 0),
                .init(id: "laptop", x: 3332, y: 500, localX: 1532, localY: 500))
            XCTAssertEqual(router.step(x: 1800, y: 500, dx: -4, dy: 0)?.id, "main")
            XCTAssertEqual(router.step(x: 3335, y: 500, dx: 4, dy: 0)?.id, "receiver")
        }
    }
    func testInvalidLayoutAndDifferentIdOrderCannotCreateRouter() {
        XCTAssertThrowsError(try NativeInputRouter(layout: "{}", ids: []))
        XCTAssertThrowsError(try NativeInputRouter(layout: layout, ids: ["receiver", "laptop", "main"]))
        XCTAssertThrowsError(try NativeInputRouter(layout: layout, ids: ["main"]))
    }
    func testMotionGuardsAndUnsharedEdgesRemainEnforced() throws {
        let router = try NativeInputRouter(layout: layout, ids: ["main", "laptop", "receiver"])
        XCTAssertNil(router.step(x: 0, y: 0, dx: Int64.max, dy: 0))
        XCTAssertNil(router.step(x: -1, y: -1, dx: 1, dy: 1))
        XCTAssertEqual(router.step(x: 1799, y: 1000, dx: 4, dy: 0)?.id, "main")
        XCTAssertEqual(router.step(x: 3336, y: 1000, dx: -4, dy: 0)?.id, "receiver")
    }
    func testActualLaptopReturnsAcrossEveryPixelOfBothSharedMacEdges() throws {
        let actual = """
            {"blocks":[{"id":"main","name":"Mac","x":1127,"y":0,"width":1800,"height":1125,"ppi":100,"dell":false},{"id":"laptop","name":"Windows","x":2927,"y":0,"width":1536,"height":864,"ppi":125,"dell":false},{"id":"receiver","name":"Mac extension","x":2038,"y":-1080,"width":1920,"height":1080,"ppi":100,"dell":true}]}
            """
        let router = try NativeInputRouter(layout: actual, ids: ["main", "laptop", "receiver"])
        let main = AppState.Block(
            id: "main", name: "Mac", x: 1127, y: 0, width: 1800, height: 1125, ppi: 100, dell: false)
        for y in 0..<864 {
            let step = try XCTUnwrap(router.step(x: 2927, y: Int64(y), dx: -1, dy: 0))
            XCTAssertEqual(step.id, "main")
            let landing = NativeSurfaceMapping.arrivalPoint(
                from: CGPoint(x: 2927, y: Double(y)), to: CGPoint(x: Double(step.x), y: Double(step.y)), block: main)
            let native = NativeSurfaceMapping.nativePoint(
                landing, block: main, bounds: CGRect(x: 0, y: 0, width: 1800, height: 1125))
            XCTAssertEqual(native.x, 1791, accuracy: 0.0001)
            XCTAssertEqual(native.y, Double(y), accuracy: 0.0001)
        }
        for x in 2927..<3958 {
            XCTAssertEqual(router.step(x: Int64(x), y: 0, dx: 0, dy: -1)?.id, "receiver")
        }
        // Outside the top shared span must not jump to a disconnected Mac pixel.
        XCTAssertEqual(router.step(x: 3958, y: 0, dx: 0, dy: -1)?.id, "laptop")
    }
}
