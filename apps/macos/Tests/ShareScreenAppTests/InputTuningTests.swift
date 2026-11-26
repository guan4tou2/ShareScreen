import XCTest

@testable import ShareScreenApp

final class InputTuningTests: XCTestCase {
    func testPointerGainKeepsFractionalMovementAndDirection() {
        var scale = InputMotionScale()
        XCTAssertEqual((0..<4).reduce(Int64(0)) { n, _ in n + scale.movement(dx: 1, dy: 0, gain: 1.5).x }, 6)
        XCTAssertEqual((0..<4).reduce(Int64(0)) { n, _ in n + scale.movement(dx: -1, dy: 0, gain: 1.5).x }, -6)
        scale.reset()
        XCTAssertEqual(scale.movement(dx: 1, dy: -1, gain: 0.5).x, 0)
        let next = scale.movement(dx: 1, dy: -1, gain: 0.5)
        XCTAssertEqual(next.x, 1)
        XCTAssertEqual(next.y, -1)
    }
    func testContinuousTrackpadPointsAreNotWholeWheelNotches() {
        var scale = InputMotionScale()
        XCTAssertEqual(scale.scroll(horizontal: false, continuous: true, points: 40, lines: 1, gain: 0.5), 60)
        XCTAssertEqual(scale.scroll(horizontal: false, continuous: false, points: 999, lines: 1, gain: 0.5), 60)
        XCTAssertEqual(scale.scroll(horizontal: true, continuous: true, points: -40, lines: -1, gain: 0.5), -60)
    }
    func testSmallScrollsAccumulateAndAxesStayIndependent() {
        var scale = InputMotionScale()
        let sum = (0..<8).reduce(Int64(0)) { n, _ in
            n + scale.scroll(horizontal: false, continuous: true, points: 0.25, lines: 0, gain: 0.5)
        }
        XCTAssertEqual(sum, 3)
        XCTAssertEqual(scale.scroll(horizontal: true, continuous: true, points: 0.25, lines: 0, gain: 0.5), 0)
        scale.reset()
        XCTAssertEqual(scale.scroll(horizontal: false, continuous: true, points: 0.25, lines: 0, gain: 0.5), 0)
    }
    func testMalformedAndLargeTuningCannotOverflowInput() {
        XCTAssertEqual(InputTuning(pointer: nil, scroll: nil), .recommended)
        XCTAssertEqual(InputTuning(pointer: .nan, scroll: .infinity), .recommended)
        XCTAssertEqual(InputTuning(pointer: 99, scroll: -1), InputTuning(pointer: 3, scroll: 0.1))
        var scale = InputMotionScale()
        XCTAssertEqual(scale.movement(dx: Int64.max, dy: Int64.min, gain: 3).x, 100_000)
        XCTAssertEqual(scale.scroll(horizontal: false, continuous: true, points: .nan, lines: 0, gain: 1), 0)
        XCTAssertEqual(
            scale.scroll(horizontal: false, continuous: false, points: 0, lines: Int64.max, gain: 1.5), 12_000)
    }
    func testTuningSurvivesRestartAndOldConfigUsesRecommendedDefaults() throws {
        let directory = NSTemporaryDirectory() + UUID().uuidString
        defer { try? FileManager.default.removeItem(atPath: directory) }
        let store = ConfigStore(directory: directory)
        let app = AppState(store: store, demoProvider: { "{}" })
        XCTAssertEqual(app.pointerGain, 1.5)
        XCTAssertEqual(app.scrollGain, 0.5)
        app.pointerGain = 2.1
        app.scrollGain = 0.3
        app.updateInputTuning()
        let restored = AppState(store: store, demoProvider: { "{}" })
        XCTAssertEqual(restored.pointerGain, 2.1)
        XCTAssertEqual(restored.scrollGain, 0.3)
        let decoded = try ConfigStore.decode(Data("{\"version\":1}".utf8))
        XCTAssertNil(decoded.pointerGain)
        XCTAssertNil(decoded.scrollGain)
        XCTAssertNil(decoded.extensionPointerGain)
    }
    func testLegacyExtensionSpeedIsPreservedButDoesNotChangeNativeTuning() throws {
        let directory = NSTemporaryDirectory() + UUID().uuidString
        defer { try? FileManager.default.removeItem(atPath: directory) }
        var store = ConfigStore(directory: directory)
        var old = StoredConfigV1()
        old.extensionPointerGain = 2.4
        try store.save(old)
        let app = AppState(store: store, demoProvider: { "{}" })
        app.applySpeedPreset(.fast)
        if case .found(let saved) = store.load() {
            XCTAssertEqual(saved.extensionPointerGain, 2.4)
        } else {
            XCTFail("Original config should remain readable")
        }
        XCTAssertEqual(app.pointerGain, 2.2)
        XCTAssertEqual(app.scrollGain, 0.8)
    }
}
