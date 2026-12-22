import XCTest

@testable import ShareScreenApp

final class VideoPipelineTests: XCTestCase {
    private func mac(captured: Double, sent: Double, encode: Double, send: Double = 1) -> EncodedFrameGate.Snapshot {
        .init(capturedFPS: captured, sentFPS: sent, droppedFPS: 0, averageEncodeMS: encode, averageSendMS: send)
    }
    private func receiver(received: UInt32, painted: UInt32, decode: UInt32) -> ReceiverPerformance {
        ReceiverPerformance(
            stream_id: 1, received_fps_milli: received, painted_fps_milli: painted, decode_us: decode, convert_us: 1000,
            paint_us: 2000, width: 1920, height: 1080, overwritten_fps_milli: 0)
    }

    func testEveryStageKeepingUpHasNoBottleneck() {
        let pipeline = VideoPipeline(
            mac: mac(captured: 60, sent: 59.5, encode: 6), writtenFPS: 59.5,
            receiver: receiver(received: 59_400, painted: 59_000, decode: 5000), targetFPS: 60)
        XCTAssertNil(pipeline.bottleneck)
        XCTAssertTrue(pipeline.summary.hasSuffix("各階段跟得上 60 fps"))
    }

    func testSlowDecodeIsNamed() {
        let pipeline = VideoPipeline(
            mac: mac(captured: 60, sent: 60, encode: 6), writtenFPS: 60,
            receiver: receiver(received: 60_000, painted: 41_000, decode: 22_000), targetFPS: 60)
        XCTAssertEqual(pipeline.bottleneck, "解碼")
    }

    func testRateDropBetweenStagesIsNamed() {
        let pipeline = VideoPipeline(
            mac: mac(captured: 60, sent: 60, encode: 6), writtenFPS: 44,
            receiver: receiver(received: 44_000, painted: 44_000, decode: 5000), targetFPS: 60)
        XCTAssertEqual(pipeline.bottleneck, "交給連線")
    }

    func testMissingReceiverStatsStillSummarizesMacStages() {
        let pipeline = VideoPipeline(
            mac: mac(captured: 30, sent: 30, encode: 4), writtenFPS: nil, receiver: nil, targetFPS: 30)
        XCTAssertEqual(pipeline.stages.map(\.name), ["擷取", "編碼", "交給連線"])
        XCTAssertNil(pipeline.bottleneck)
    }
}
