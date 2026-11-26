import XCTest

@testable import ShareScreenApp

final class VirtualDisplayPlacementTests: XCTestCase {
    private let size = CGSize(width: 1920, height: 1080)
    private func block(_ id: String, _ x: Int64, _ y: Int64, _ width: Int64, _ height: Int64) -> AppState.Block {
        AppState.Block(id: id, name: id, x: x, y: y, width: width, height: height, ppi: 100, dell: false)
    }
    private func mac(_ block: AppState.Block, native: CGRect) -> VirtualDisplayPlacement.MacDisplay {
        VirtualDisplayPlacement.MacDisplay(block: block, native: native)
    }
    private let main = CGRect(x: 0, y: 0, width: 1800, height: 1125)

    /// The arrangement of the 2026-11-26 hardware runs: extension above the Mac, shifted left.
    func testSavedArrangementPlacesTheExtensionAboveTheMacWithTheSameOffset() {
        let origin = VirtualDisplayPlacement.alignedOrigin(
            receiver: block("ext", 3507, -1080, 1920, 1080),
            macs: [mac(block("mac", 4463, 0, 1800, 1125), native: main)], size: size)
        XCTAssertEqual(origin, CGPoint(x: -956, y: -1080))
    }

    func testEachSideOfTheMacIsMirroredNatively() {
        let macBlock = block("mac", 1000, 1000, 1800, 1125)
        func origin(_ receiver: AppState.Block) -> CGPoint? {
            VirtualDisplayPlacement.alignedOrigin(receiver: receiver, macs: [mac(macBlock, native: main)], size: size)
        }
        XCTAssertEqual(origin(block("ext", 2800, 1100, 1920, 1080)), CGPoint(x: 1800, y: 100))
        XCTAssertEqual(origin(block("ext", -920, 900, 1920, 1080)), CGPoint(x: -1920, y: -100))
        XCTAssertEqual(origin(block("ext", 1200, 2125, 1920, 1080)), CGPoint(x: 200, y: 1125))
        XCTAssertEqual(origin(block("ext", 800, -80, 1920, 1080)), CGPoint(x: -200, y: -1080))
    }

    func testReceiverThatOnlyTouchesWindowsOrACornerHasNoAlignedOrigin() {
        let macBlock = block("mac", 0, 0, 1800, 1125)
        let beyondWindows = block("ext", 3336, 0, 1920, 1080)
        XCTAssertNil(
            VirtualDisplayPlacement.alignedOrigin(
                receiver: beyondWindows, macs: [mac(macBlock, native: main)], size: size))
        let corner = block("ext", 1800, 1125, 1920, 1080)
        XCTAssertNil(
            VirtualDisplayPlacement.alignedOrigin(receiver: corner, macs: [mac(macBlock, native: main)], size: size))
    }

    func testScaledMacArrangementKeepsTheNativeOffsetProportional() {
        // Logical block is half the native size: a 300-unit logical offset is 600 native points.
        let origin = VirtualDisplayPlacement.alignedOrigin(
            receiver: block("ext", 300, -540, 960, 540),
            macs: [mac(block("mac", 0, 0, 900, 562), native: CGRect(x: 0, y: 0, width: 1800, height: 1124))],
            size: size)
        XCTAssertEqual(origin, CGPoint(x: 600, y: -1080))
    }

    func testPlacementNeverCoversAnotherMacDisplay() {
        let first = mac(block("mac", 0, 0, 1800, 1125), native: main)
        // A second Mac display already sits where the extension would go natively.
        let second = mac(
            block("second", 5000, 5000, 1920, 1080), native: CGRect(x: 0, y: -1080, width: 1920, height: 1080))
        XCTAssertNil(
            VirtualDisplayPlacement.alignedOrigin(
                receiver: block("ext", 0, -1080, 1920, 1080), macs: [first, second], size: size))
    }

    func testDetachedOriginMeetsTheDisplaysOnlyAtTheBottomRightCorner() {
        XCTAssertEqual(VirtualDisplayPlacement.detachedOrigin(existing: [main]), CGPoint(x: 1800, y: 1125))
        XCTAssertEqual(
            VirtualDisplayPlacement.detachedOrigin(existing: [main, CGRect(x: 1800, y: 0, width: 2560, height: 1440)]),
            CGPoint(x: 4360, y: 1440))
        XCTAssertNil(VirtualDisplayPlacement.detachedOrigin(existing: []))
    }

    func testInvalidSizesAndEmptyInventoryGiveNoOrigin() {
        let receiver = block("ext", 0, -1080, 1920, 1080)
        XCTAssertNil(VirtualDisplayPlacement.alignedOrigin(receiver: receiver, macs: [], size: size))
        XCTAssertNil(
            VirtualDisplayPlacement.alignedOrigin(
                receiver: receiver, macs: [mac(block("mac", 0, 0, 1800, 1125), native: main)], size: .zero))
    }
}
