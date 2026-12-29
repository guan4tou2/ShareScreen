import VideoToolbox
import XCTest

@testable import ShareScreenApp

final class WirelessTuningTests: XCTestCase {
    func testBlockedWritesLowerTheBitrateBeforeFramesAreLost() {
        var rate = RateControl()
        var current = 16_000_000
        for _ in 0..<3 {
            current = rate.target(
                base: 16_000_000, current: current, rtt: 5, sent: 60, dropped: 0, writtenFPS: 60, writeMS: 12,
                frameMS: 1000.0 / 60)
        }
        XCTAssertEqual(current, 12_000_000)
    }

    func testQuickWritesStillAllowTheBitrateToRecover() {
        var rate = RateControl()
        var current = 8_000_000
        for _ in 0..<8 {
            current = rate.target(
                base: 16_000_000, current: current, rtt: 5, sent: 60, dropped: 0, writtenFPS: 60, writeMS: 1,
                frameMS: 1000.0 / 60)
        }
        XCTAssertEqual(current, 9_600_000)
    }

    func testOrderedStreamsRefreshEveryTwoSecondsAndIndependentFramesStayAllKey() {
        XCTAssertEqual(StreamProfile(fps: 60, inter: true).keyFrameInterval, 120)
        XCTAssertEqual(StreamProfile(fps: 30, inter: false).keyFrameInterval, 1)
    }

    func testWiFiLimitsTheExtendedDesktopTo1080p() {
        let fourK = StreamProfile(height: 2160, fps: 60, hevc: true, adaptive: true, inter: nil)
        XCTAssertEqual(fourK.limited(wireless: true).height, 1080)
        XCTAssertEqual(fourK.limited(wireless: true).fps, 60)
        XCTAssertEqual(fourK.limited(wireless: false).height, 2160)
    }

    func testWiFiOnlyIsolationHintAppearsOnlyForWirelessFailures() throws {
        let wired = try XCTUnwrap(WorkspaceIssue.explain("tcp connect: timed out"))
        let wireless = try XCTUnwrap(WorkspaceIssue.explain("tcp connect: timed out", wireless: true))
        XCTAssertFalse(wired.detail.contains("Wi-Fi"))
        XCTAssertTrue(wireless.detail.contains("不允許裝置互連"))
    }

    func testWiFiOnlyIgnoresLinkLocalWiredAddresses() {
        func adapter(_ kind: String, _ address: String) -> NetworkAdapter {
            NetworkAdapter(id: kind, name: kind, kind: kind, up: true, addresses: [address], link_speed_bps: nil)
        }
        let cafe = NetworkInventory(
            adapters: [adapter("wifi", "10.0.0.5"), adapter("thunderbolt", "169.254.3.4")], listeners: [], error: nil)
        XCTAssertTrue(cafe.onWiFiOnly)
        let office = NetworkInventory(
            adapters: [adapter("wifi", "10.0.0.5"), adapter("ethernet", "192.168.1.9")], listeners: [], error: nil)
        XCTAssertFalse(office.onWiFiOnly)
    }

    func testQueueingDelayLowersTheBitrateAndBlocksRecovery() {
        var rate = RateControl()
        var current = 16_000_000
        func sample(queue: Double) {
            current = rate.target(
                base: 16_000_000, current: current, rtt: 5, sent: 60, dropped: 0, writtenFPS: 60, writeMS: 1,
                frameMS: 1000.0 / 60, queueMS: queue)
        }
        for _ in 0..<3 { sample(queue: 45) }
        XCTAssertEqual(current, 12_000_000)
        // A moderate queue neither lowers nor raises the bitrate.
        for _ in 0..<10 { sample(queue: 20) }
        XCTAssertEqual(current, 12_000_000)
        for _ in 0..<8 { sample(queue: 2) }
        XCTAssertEqual(current, 13_600_000)
    }
}

final class KeyFrameIntervalTests: XCTestCase {
    func testAReceiverThatAsksGetsRareKeyFramesAndOthersKeepTwoSeconds() {
        let profile = StreamProfile(fps: 60, inter: true)
        XCTAssertEqual(profile.keyFrameInterval(receiverAsks: true), 1200)
        XCTAssertEqual(profile.keyFrameInterval(receiverAsks: false), 120)
        XCTAssertEqual(StreamProfile(fps: 30, inter: false).keyFrameInterval(receiverAsks: true), 1)
    }

    func testLatencyHintsAreTheTwoEncoderSpeedSettings() {
        let keys = DisplayStreamEngine.latencyHints.map { $0.0 as String }
        XCTAssertEqual(
            keys,
            [
                kVTCompressionPropertyKey_MaxFrameDelayCount as String,
                kVTCompressionPropertyKey_PrioritizeEncodingSpeedOverQuality as String,
            ])
    }
}
