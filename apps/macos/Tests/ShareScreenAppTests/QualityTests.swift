import CoreMedia
import XCTest

@testable import ShareScreenApp

final class QualityTests: XCTestCase {
    func testSlowVideoWritesWithHealthyControlLink() {
        var rate = RateControl()
        var current = 72_000_000
        func sample(_ written: Double?, sent: Double = 52) {
            current = rate.target(
                base: 72_000_000, current: current, rtt: 1,
                sent: sent, dropped: 0, writtenFPS: written)
        }
        sample(9)
        XCTAssertEqual(current, 72_000_000)
        // Samples are half a second apart: the second bad one, one second in, cuts.
        sample(9)
        XCTAssertEqual(current, 54_000_000)
        for _ in 0..<20 { sample(9) }
        XCTAssertEqual(current, 18_000_000)
        for _ in 0..<8 { sample(43) }
        XCTAssertEqual(current, 18_000_000)
        for _ in 0..<8 { sample(51) }
        XCTAssertEqual(current, 25_200_000)
    }

    func testNoWritePenaltyOnSparseOrUnavailableSamples() {
        var rate = RateControl()
        for _ in 0..<4 {
            for (sent, written) in [(8.0, 1.0 as Double?), (50, nil), (50, .nan), (50, -1)] {
                XCTAssertEqual(
                    rate.target(
                        base: 100, current: 100, rtt: 2, sent: sent,
                        dropped: 0, writtenFPS: written), 100)
            }
        }
    }

    func testIdleTailTimestampsAreMonotonic() {
        let t = CMTime(value: 10, timescale: 60)
        XCTAssertEqual(DisplayStreamEngine.monotonicTime(t, after: .invalid, fps: 60), t)
        XCTAssertEqual(DisplayStreamEngine.monotonicTime(t, after: t, fps: 60), CMTime(value: 11, timescale: 60))
        XCTAssertEqual(DisplayStreamEngine.monotonicTime(t, after: .zero, fps: 60), t)
    }
    func testAnnexBWithMixedPrefixes() {
        XCTAssertEqual(
            WindowsAVC.units(Data([0, 0, 0, 1, 103, 12, 0, 0, 1, 104, 22])), [Data([103, 12]), Data([104, 22])])
        XCTAssertNil(WindowsAVC.units(Data([0, 0, 0, 1, 103, 0, 0, 1])))
        XCTAssertNil(WindowsAVC.units(Data([1, 2, 3, 4, 5])))
    }
    /// What a Windows receiver declares (the session's legacy default for one).
    static let windows = PeerVideoCapabilities(
        codecs: ["h264_intra", "h264_inter", "hevc_inter"], max_width: 3840, max_height: 2160, max_fps: 60,
        color_ranges: ["studio"])
    func testCodecNegotiation() {
        let automatic = StreamProfile.responsive
        let chain = automatic.candidates(receiver: Self.windows)
        guard chain.count == 3 else { return XCTFail("missing codec fallback") }
        XCTAssertEqual(chain.map(\.hevc), [true, false, false])
        XCTAssertEqual(chain.map(\.inter), [true, true, false])
        XCTAssertEqual(chain.map(\.bitrate), [12_000_000, 16_000_000, 72_000_000])
        XCTAssertEqual(automatic.candidates(receiver: nil), [])
        XCTAssertEqual(chain[1].candidates(receiver: Self.windows), Array(chain.dropFirst()))
        // Independent frames are only the automatic fallback; a 0.14 setting that chose them counts as automatic.
        XCTAssertEqual(chain[2].candidates(receiver: Self.windows), chain)
    }
    func testWithoutHEVCTheBestCommonFormatIsH264() {
        var noHEVC = Self.windows
        noHEVC.codecs = ["h264_intra", "h264_inter"]
        let chain = StreamProfile(height: 2160, fps: 60, hevc: true).candidates(receiver: noHEVC)
        XCTAssertEqual(chain.map(\.hevc), [false, false])
        XCTAssertEqual(chain.map(\.inter), [true, false])
        XCTAssertEqual(chain.first?.height, 2160)
    }
    func testAnOlderReleaseGetsOnlyIndependentFrames() {
        let older = PeerVideoCapabilities(
            codecs: ["h264_intra"], max_width: 3840, max_height: 2160, max_fps: 60, color_ranges: ["studio"])
        let chain = StreamProfile(height: 1440, fps: 60, hevc: true).candidates(receiver: older)
        XCTAssertEqual(chain.count, 1)
        XCTAssertEqual(chain.first?.inter, false)
        XCTAssertEqual(chain.first?.height, 1440)
        XCTAssertEqual(
            StreamProfile(inter: true).candidates(receiver: PeerVideoCapabilities(codecs: ["jpeg"])), [])
    }
    func testAReceiverWithLowerLimitsGetsTheLargestSizeAndRateItTakes() {
        var smaller = Self.windows
        smaller.max_width = 2560
        smaller.max_height = 1440
        smaller.max_fps = 30
        let chain = StreamProfile(height: 2160, fps: 60, hevc: true).candidates(receiver: smaller)
        XCTAssertEqual(chain.map(\.height), [1440, 1440, 1440])
        XCTAssertEqual(chain.map(\.fps), [30, 30, 30])
        XCTAssertTrue(chain.allSatisfy { smaller.allows($0) })
        var tiny = Self.windows
        tiny.max_height = 720
        XCTAssertEqual(StreamProfile().candidates(receiver: tiny), [])
    }
    func testReceiverCapabilitiesDecodeFromTheSessionStatus() throws {
        let json = #"""
            {"state":"connected","error":null,"peer_fingerprint":null,"monitors":[],
             "peer_video_caps":{"codecs":["h264_inter"],"max_width":1920,"max_height":1080,"max_fps":30,
             "color_ranges":["studio"]}}
            """#
        let snapshot = try JSONDecoder().decode(SessionSnapshot.self, from: Data(json.utf8))
        XCTAssertEqual(snapshot.peer_video_caps?.codecs, ["h264_inter"])
        XCTAssertEqual(snapshot.peer_video_caps?.max_fps, 30)
        let older = try JSONDecoder().decode(
            SessionSnapshot.self,
            from: Data(#"{"state":"connected","error":null,"peer_fingerprint":null,"monitors":[]}"#.utf8))
        XCTAssertNil(older.peer_video_caps)
    }
    func testQuality() {
        let high = StreamProfile(height: 2160, fps: 60, hevc: true)
        XCTAssertEqual(high.width, 3840)
        XCTAssertTrue(Self.windows.allows(high))
        XCTAssertFalse(PeerVideoCapabilities().allows(high))
        XCTAssertEqual(StreamProfile(height: 123).normalized, StreamProfile())
        var rate = RateControl()
        var current = 100
        for _ in 0..<3 { current = rate.target(base: 100, current: current, rtt: 120, sent: 20, dropped: 0) }
        XCTAssertEqual(current, 75)
        for _ in 0..<8 { current = rate.target(base: 100, current: current, rtt: 5, sent: 30, dropped: 0) }
        XCTAssertEqual(current, 85)
    }
    func testOptions() {
        let options = InputOptions(invert: true, accelerate: true, swap: true)
        for code in UInt16(0)...130 { XCTAssertEqual(options.mapped(options.mapped(code)), code) }
        XCTAssertEqual(options.mapped(55), 59)
        XCTAssertEqual(options.motion(1, dx: 1, dy: 0), 1)
        XCTAssertEqual(options.motion(1, dx: 100, dy: 0), 1.75)
    }
}

extension QualityTests {
    func testDeviceSwitch() throws {
        let directory = FileManager.default.temporaryDirectory.appendingPathComponent(UUID().uuidString)
        defer { try? FileManager.default.removeItem(at: directory) }
        let store = ConfigStore(directory: directory.path)
        let a = String(repeating: "a", count: 64)
        let b = String(repeating: "b", count: 64)
        let app = AppState(store: store)
        app.expectedFingerprint = a
        app.remoteAddress = "192.168.1.1:80"
        app.pointerGain = 2.2
        app.invertScroll = true
        app.streamProfile.height = 1440
        app.saveConnectionSettings()
        app.remoteAddress = "192.168.1.2:80"
        app.selectProfile(b, pairedNow: true)
        XCTAssertFalse(app.invertScroll)
        XCTAssertFalse(app.clipboardSync)
        XCTAssertEqual(app.streamProfile.height, 1080)
        let reloaded = AppState(store: store)
        reloaded.selectProfile(a)
        XCTAssertEqual(reloaded.remoteAddress, "192.168.1.1:80")
        XCTAssertEqual(reloaded.pointerGain, 2.2)
        XCTAssertTrue(reloaded.invertScroll)
        XCTAssertEqual(reloaded.streamProfile.height, 1440)
    }
    func testFallback() {
        let adapter = NetworkAdapter(id: "x", name: "x", kind: "wifi", up: true, addresses: [], link_speed_bps: nil)
        let a = LinkCandidate(address: "a", adapter: adapter)
        let b = LinkCandidate(address: "b", adapter: adapter)
        let c = LinkCandidate(address: "c", adapter: adapter)
        XCTAssertEqual(LinkCandidate.retryOrder([a, b, b, c], failed: "a", denied: ["c": .distantFuture]), [b, a])
    }
    func testFileQueueDecodesAndShowsProgress() throws {
        let json = #"""
            {"files":[{"id":3,"name":"報告.pdf","size":2048}],"progress":{"sent":4,"send_total":10,"received":0,"receive_total":0},"limit":268435456,"notice":"待收檔案已滿"}
            """#
        let queue = try JSONDecoder().decode(FileQueue.self, from: Data(json.utf8))
        XCTAssertEqual(queue.files.first?.name, "報告.pdf")
        XCTAssertEqual(queue.limit >> 20, 256)
        XCTAssertEqual(queue.progressLabel, "傳送中 40%")
        XCTAssertTrue(queue.sending)
        XCTAssertEqual(queue.notice, "待收檔案已滿")
        var done = queue
        done.progress.sent = 10
        XCTAssertNil(done.progressLabel, "a finished transfer shows nothing")
        done.progress.received = 1
        done.progress.receive_total = 4
        XCTAssertEqual(done.progressLabel, "接收中 25%")
    }
}

extension QualityTests {
    func testResponsivePreset() {
        let p = StreamProfile.responsive
        XCTAssertEqual(p.fps, 60)
        XCTAssertEqual(p.width, 1920)
        XCTAssertEqual(p.normalized, p)
        XCTAssertEqual(p.candidates(receiver: Self.windows).map(\.fps), [60, 60, 60])
    }

    /// Half-second samples of a Wi-Fi burst: the queue climbs, the rate drops within a second of
    /// the climb, and after the burst it comes back in 10% steps without swinging down again.
    func testAWiFiBurstCutsWithinASecondAndRecoversSmoothly() {
        var rate = RateControl()
        let base = 16_000_000
        var current = base
        var history: [Int] = []
        func sample(queue: Double, written: Double = 30) {
            current = rate.target(
                base: base, current: current, rtt: 5, sent: 30, dropped: 0, writtenFPS: written,
                writeMS: 1, frameMS: 1000.0 / 30, queueMS: queue)
            history.append(current)
        }
        sample(queue: 4)
        sample(queue: 5)
        // Burst starts: 14, 26 ms. The climb alone cuts a fifth before the queue reaches 30 ms.
        sample(queue: 14)
        XCTAssertEqual(current, base)
        sample(queue: 26)
        XCTAssertEqual(current, base * 4 / 5, "cut one second into the burst")
        // Still bad for a second: a further quarter.
        sample(queue: 45)
        sample(queue: 48)
        XCTAssertEqual(current, base * 4 / 5 * 3 / 4)
        let low = current
        // The burst ends. Recovery waits four seconds per 10% step and never drops.
        let before = history.count
        for _ in 0..<40 { sample(queue: 3) }
        let recovery = Array(history[before...])
        XCTAssertTrue(zip(recovery, recovery.dropFirst()).allSatisfy { $1 >= $0 }, "\(recovery)")
        XCTAssertEqual(recovery[6], low, "no step before four seconds")
        XCTAssertEqual(recovery[7], low + base / 10)
        XCTAssertEqual(current, base)
    }
    func testNoisyQueuesDoNotCut() {
        var rate = RateControl()
        var current = 100
        for queue in [2.0, 6, 3, 9, 4, 11, 5, .nan, -1, 8] {
            current = rate.target(base: 100, current: current, rtt: 5, sent: 30, dropped: 0, queueMS: queue)
        }
        XCTAssertEqual(current, 100)
        XCTAssertFalse(RateControl.rising([1, 5, 9]), "below 12 ms is noise")
        XCTAssertFalse(RateControl.rising([10, 20, 22]), "a step under 3 ms is not a climb")
        XCTAssertTrue(RateControl.rising([4, 9, 16]))
    }
    func testChoiceLabelDescribesTheSavedPreferenceNotAStream() {
        // A 0.14 preference saved independent frames; 0.15 treats it as automatic, HEVC first.
        let legacy = StreamProfile(height: 1080, fps: 30, hevc: false, adaptive: true, inter: false)
        XCTAssertEqual(legacy.choiceLabel, "1080p，30 fps，優先 HEVC")
        XCTAssertEqual(StreamProfile().choiceLabel, "1080p，30 fps，優先 HEVC")
        XCTAssertEqual(StreamProfile.macReceiver.choiceLabel, "1080p，30 fps，H.264")
        XCTAssertEqual(legacy.label, "1080p，30 fps，H.264，獨立幀", "a running stream keeps its exact format")
    }
    func testSharpTextLeadsOnlyOnAWiredLinkToAReceiverThatTakes444() {
        var sharp = StreamProfile(height: 1080, fps: 60, hevc: true, adaptive: true, inter: true)
        sharp.sharpText = true
        var receiver = PeerVideoCapabilities(
            codecs: ["h264_intra", "h264_inter", "hevc_inter", "hevc_444"], max_width: 3840, max_height: 2160,
            max_fps: 60, color_ranges: ["studio"])
        let wired = sharp.candidates(receiver: receiver, wired: true)
        XCTAssertEqual(wired.first?.chroma444, true)
        XCTAssertEqual(wired.first?.label, "1080p，60 fps，HEVC 4:4:4，低延遲")
        XCTAssertNil(wired.dropFirst().first?.chroma444, "plain HEVC follows as the fallback")
        XCTAssertGreaterThan(wired[0].bitrate, wired[1].bitrate)
        XCTAssertFalse(sharp.candidates(receiver: receiver, wired: false).contains { $0.chroma444 == true })
        sharp.sharpText = nil
        XCTAssertFalse(sharp.candidates(receiver: receiver, wired: true).contains { $0.chroma444 == true })
        sharp.sharpText = true
        receiver.codecs.removeAll { $0 == "hevc_444" }
        XCTAssertFalse(sharp.candidates(receiver: receiver, wired: true).contains { $0.chroma444 == true })
        // Never saved: the next stream decides again.
        XCTAssertNil(wired[0].normalized.chroma444)
        XCTAssertEqual(wired[0].normalized.sharpText, true)
        XCTAssertEqual(DisplayStreamEngine.sharpFormat(fullRange: true), kCVPixelFormatType_444YpCbCr8BiPlanarFullRange)
    }
}

