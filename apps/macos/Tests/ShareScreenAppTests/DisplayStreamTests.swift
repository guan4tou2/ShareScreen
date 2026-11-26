import XCTest

@testable import ShareScreenApp

final class DisplayStreamTests: XCTestCase {
    func block(_ id: String, _ x: Int64, _ width: Int64 = 100) -> AppState.Block {
        .init(id: id, name: id, x: x, y: 0, width: width, height: 100, ppi: 100, dell: id == "dell")
    }
    func testAnnexBConversionPreservesNALsAndRejectsTruncation() {
        let avcc = Data([0, 0, 0, 2, 0x65, 1, 0, 0, 0, 1, 6])
        XCTAssertEqual(DisplayStreamEngine.annexB(avcc), Data([0, 0, 0, 1, 0x65, 1, 0, 0, 0, 1, 6]))
        XCTAssertNil(DisplayStreamEngine.annexB(Data([0, 0, 0, 10, 0x65])))
        XCTAssertNil(DisplayStreamEngine.annexB(Data([0, 0, 0, 0])))
        XCTAssertNil(DisplayStreamEngine.annexB(Data()))
    }
    func testVirtualSurfaceMapsSavedTopologyIntoIndependentNativeSpace() {
        let dell = block("dell", 200, 1280)
        let bounds = CGRect(x: 18000, y: 0, width: 1920, height: 1080)
        XCTAssertEqual(
            NativeSurfaceMapping.nativePoint(CGPoint(x: 839.5, y: 49.5), block: dell, bounds: bounds),
            CGPoint(x: 18959.5, y: 539.5))
        XCTAssertEqual(
            NativeSurfaceMapping.nativePoint(CGPoint(x: 1479, y: 99), block: dell, bounds: bounds),
            CGPoint(x: 19919, y: 1079))
        XCTAssertEqual(
            NativeSurfaceMapping.nativePoint(CGPoint(x: 2000, y: 200), block: dell, bounds: bounds),
            CGPoint(x: 19919, y: 1079))
    }
    func testMacWindowDragSkipsIntermediateWindowsAndPreservesDirection() {
        let mac = block("mac", 0)
        let windows = block("windows", 100)
        let dell = block("dell", 200)
        let blocks = [mac, windows, dell]
        let native: Set<String> = ["mac", "dell"]
        let jump = NativeSurfaceMapping.dragDestination(
            source: mac, point: CGPoint(x: 101, y: 50), dx: 3, dy: 0, blocks: blocks, nativeIDs: native)
        XCTAssertEqual(jump?.id, "dell")
        XCTAssertEqual(jump?.point, CGPoint(x: 200, y: 50))
        XCTAssertNil(
            NativeSurfaceMapping.dragDestination(
                source: mac, point: CGPoint(x: 0, y: 50), dx: -3, dy: 0, blocks: blocks, nativeIDs: native))
        let back = NativeSurfaceMapping.dragDestination(
            source: dell, point: CGPoint(x: 199, y: 50), dx: -3, dy: 0, blocks: blocks, nativeIDs: native)
        XCTAssertEqual(back?.id, "mac")
        XCTAssertEqual(back?.point, CGPoint(x: 99, y: 50))
    }
}
