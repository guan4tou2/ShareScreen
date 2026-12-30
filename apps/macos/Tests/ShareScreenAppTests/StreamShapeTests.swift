import XCTest

@testable import ShareScreenApp

/// Task 2.2: the picture follows the receiving screen's shape, uses 0–255 when the receiver
/// takes it, and falls back to 16:9 studio range for receivers that do not.
final class StreamShapeTests: XCTestCase {
    static let windows015 = PeerVideoCapabilities(
        codecs: ["h264_intra", "h264_inter", "hevc_inter"], max_width: 3840, max_height: 2160, max_fps: 60,
        color_ranges: ["studio", "full"], any_aspect: true)

    func size(_ tier: Int, _ w: Double, _ h: Double) -> [Int]? {
        StreamProfile(height: tier).shaped(to: CGSize(width: w, height: h)).map { [$0.width, $0.pixelHeight] }
    }
    func testShapesFollowTheScreenAndStayAligned() throws {
        XCTAssertNil(size(1080, 1920, 1080), "16:9 keeps the standard size")
        XCTAssertNil(size(1080, 3840, 2160), "16:9 at any size keeps the standard size")
        XCTAssertEqual(size(1080, 1920, 1200), [1920, 1200], "16:10 near the tier keeps its own pixels")
        XCTAssertEqual(size(1440, 2560, 1600), [2560, 1600])
        XCTAssertEqual(size(1080, 2560, 1080), [2560, 1080], "21:9 within 1.4x of the tier")
        XCTAssertEqual(size(1440, 3440, 1440), [3440, 1440])
        // Portrait 1080 wide rounds down to 1072: widths are multiples of 16.
        XCTAssertEqual(size(1080, 1080, 1920), [1072, 1920])
        // Far more pixels than the tier: scaled to about the tier's pixel count, same shape.
        let scaled = try XCTUnwrap(size(1080, 3440, 1440))
        XCTAssertEqual(scaled[0] % 16, 0)
        XCTAssertEqual(scaled[1] % 8, 0)
        XCTAssertLessThanOrEqual(scaled[0] * scaled[1], 1920 * 1080)
        XCTAssertEqual(Double(scaled[0]) / Double(scaled[1]), 3440.0 / 1440, accuracy: 0.03)
        // 4K tier on a large portrait screen stays inside 4096 and 4K's pixel count.
        let tall = try XCTUnwrap(size(2160, 2160, 3840))
        XCTAssertLessThanOrEqual(tall[1], 4096)
        XCTAssertLessThanOrEqual(tall[0] * tall[1], 3840 * 2160)
        // Too small or nonsense.
        XCTAssertNil(size(1080, 400, 300))
        XCTAssertNil(size(1080, .infinity, 1080))
        for (w, h) in [(1920.0, 1200.0), (2560, 1080), (1080, 1920), (1280, 1024), (5120, 1440)] {
            for tier in [1080, 1440, 2160] {
                guard let s = size(tier, w, h) else { continue }
                XCTAssertTrue(PeerVideoCapabilities.freeSize(s[0], s[1]), "\(tier) \(w)x\(h) -> \(s)")
            }
        }
    }
    func testANewReceiverGetsTheShapeAndFullRange() throws {
        let chain = StreamProfile.responsive.candidates(
            receiver: Self.windows015, screen: CGSize(width: 1920, height: 1200))
        XCTAssertEqual(chain.count, 3)
        XCTAssertTrue(chain.allSatisfy { $0.width == 1920 && $0.pixelHeight == 1200 && $0.fullRange == true })
        XCTAssertTrue(chain.allSatisfy { Self.windows015.allows($0) })
        XCTAssertEqual(chain.first?.label.hasPrefix("1920×1200"), true)
    }
    func testAnOlderReceiverKeeps16By9AndStudioRange() {
        let chain = StreamProfile.responsive.candidates(
            receiver: QualityTests.windows, screen: CGSize(width: 1920, height: 1200))
        XCTAssertEqual(chain.count, 3)
        XCTAssertTrue(chain.allSatisfy { $0.frame == nil && $0.fullRange == nil && $0.pixelHeight == 1080 })
        var shaped = StreamProfile.responsive
        shaped.frame = .init(width: 1920, height: 1200)
        shaped.inter = true
        XCTAssertFalse(QualityTests.windows.allows(shaped))
        XCTAssertTrue(Self.windows015.allows(shaped))
    }
    func testSavedPreferencesDecodeAndForgetPerStreamChoices() throws {
        let old = try JSONDecoder().decode(
            StreamProfile.self, from: Data(#"{"height":1440,"fps":60,"hevc":true,"adaptive":true}"#.utf8))
        XCTAssertNil(old.frame)
        XCTAssertNil(old.fullRange)
        XCTAssertFalse(old.usesHiDPI)
        var profile = old
        profile.frame = .init(width: 2560, height: 1600)
        profile.fullRange = true
        XCTAssertEqual(profile.normalized, old)
        XCTAssertNil(profile.limited(wireless: true).frame)
    }
    func testHiDPIHalvesThePointsFrom1440p() {
        var profile = StreamProfile(height: 2160)
        profile.hiDPI = true
        XCTAssertEqual(profile.points, CGSize(width: 1920, height: 1080))
        profile.frame = .init(width: 2560, height: 1600)
        XCTAssertEqual(profile.points, CGSize(width: 1280, height: 800))
        var small = StreamProfile(height: 1080)
        small.hiDPI = true
        XCTAssertFalse(small.usesHiDPI)
        XCTAssertEqual(small.points, CGSize(width: 1920, height: 1080))
    }
    func testIdleFlushWaitsOneFrame() {
        XCTAssertEqual(DisplayStreamEngine.flushDelayMS(fps: 30), 33)
        XCTAssertEqual(DisplayStreamEngine.flushDelayMS(fps: 60), 16)
        XCTAssertEqual(DisplayStreamEngine.flushDelayMS(fps: 120), 16)
        XCTAssertEqual(DisplayStreamEngine.flushDelayMS(fps: 0), 1000)
    }
}
