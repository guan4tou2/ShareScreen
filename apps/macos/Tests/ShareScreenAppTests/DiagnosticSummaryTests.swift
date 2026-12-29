import XCTest

@testable import ShareScreenApp

final class DiagnosticSummaryTests: XCTestCase {
    private let os = OperatingSystemVersion(majorVersion: 27, minorVersion: 0, patchVersion: 1)
    func testSummaryNeverCopiesIdentityCodesNamesPathsOrRawErrors() {
        let app = RemoteLayoutTests().makeState()
        app.expectedFingerprint = "SECRET_PIN"
        app.pairingCode = "123456"
        app.pairingMessage = "SECRET_PAIRING"
        app.statusMessage = "TYPED_INPUT"
        app.connectionState = .error
        app.connectionMessage = "-----BEGIN PRIVATE KEY----- SECRET_KEY"
        app.videoPhase = .error
        app.videoMessage = "SECRET_FRAME_CONTENT"
        app.localNetwork = NetworkInventory(
            adapters: [
                .init(
                    id: "PRIVATE_ID", name: "PRIVATE_DEVICE", kind: "wifi", up: true,
                    addresses: ["192.168.1.2", "SECRET_KEY"], link_speed_bps: nil)
            ], listeners: [], error: "PRIVATE_ERROR")
        let summary = DiagnosticSummary.render(app, version: "0.5.1-dev", os: os)
        for excluded in [
            "SECRET_", "123456", "PRIVATE_PERSON", "PRIVATE_DEVICE", "PRIVATE_ID", "PRIVATE_ERROR", "TYPED_INPUT",
            "BEGIN PRIVATE KEY",
        ] { XCTAssertFalse(summary.contains(excluded), excluded) }
        XCTAssertTrue(summary.contains("版本：0.5.1-dev"))
        XCTAssertTrue(summary.contains("macOS：27.0.1"))
        XCTAssertTrue(summary.contains("192.168.1.2"))
        XCTAssertTrue(summary.contains("配對：已記住 Windows"))
    }
    func testDisconnectedSummaryDoesNotPresentOldWindowsInventoryAsCurrent() {
        let app = RemoteLayoutTests().makeState()
        app.connectionState = .connected
        app.remoteMonitors = [
            .init(id: "win", name: "PRIVATE_PANEL", x: 0, y: 0, width: 3111, height: 1999, scale: 100)
        ]
        app.loadRemoteLayout()
        app.updateConnection(.init(state: "disconnected", error: nil, peer_fingerprint: nil, monitors: []))
        app.networkSnapshot = .init(
            supported: true, local_endpoint: "10.0.0.1:4000", peer_endpoint: "10.0.0.2:53001", rtt_ms: 3, rtt_age_ms: 0,
            remote: .init(
                adapters: [
                    .init(
                        id: "remote", name: "secret", kind: "ethernet", up: true, addresses: ["10.0.0.2"],
                        link_speed_bps: nil)
                ], listeners: [], error: nil), report_age_ms: 0, video_mbps: nil)
        let summary = DiagnosticSummary.render(app, os: os)
        XCTAssertFalse(summary.contains("10.0.0.2"))
        XCTAssertFalse(summary.contains("3.0 ms"))
        XCTAssertTrue(summary.contains("對方螢幕：尚未連線，未確認"))
        XCTAssertFalse(summary.contains("3111×1999"))
        XCTAssertFalse(summary.contains("Mac 螢幕 2"))
        XCTAssertTrue(summary.contains("Mac 螢幕：目前未取得原生資訊"))
    }
    func testConnectedSummaryUsesNumericEndpointsAndOnlyFreshFiniteMetrics() {
        let app = RemoteLayoutTests().makeState()
        app.connectionState = .connected
        let remote = NetworkInventory(
            adapters: [
                .init(
                    id: "remote", name: "secret", kind: "ethernet", up: true, addresses: ["10.0.0.2"],
                    link_speed_bps: nil)
            ], listeners: [], error: nil)
        app.networkSnapshot = .init(
            supported: true, local_endpoint: "[fe80::1%PRIVATE_ZONE]:4000", peer_endpoint: "10.0.0.2:53001", rtt_ms: 3,
            rtt_age_ms: 0, remote: remote, report_age_ms: 0, video_mbps: nil)
        let fresh = DiagnosticSummary.render(app, os: os)
        XCTAssertTrue(fresh.contains("[fe80::1]:4000 → 10.0.0.2:53001"))
        XCTAssertTrue(fresh.contains("3.0 ms"))
        XCTAssertFalse(fresh.contains("PRIVATE_ZONE"))
        XCTAssertFalse(fresh.contains("secret"))
        app.networkSnapshot = .init(
            supported: true, local_endpoint: "SECRET_ADDRESS", peer_endpoint: nil, rtt_ms: Double.infinity,
            rtt_age_ms: 0, remote: remote, report_age_ms: 15_001, video_mbps: nil)
        let stale = DiagnosticSummary.render(app, os: os)
        XCTAssertFalse(stale.contains("SECRET_ADDRESS"))
        XCTAssertFalse(stale.contains("inf"))
        XCTAssertFalse(stale.contains("10.0.0.2"))
        XCTAssertTrue(stale.contains("未取得近期資料"))
    }
    func testKnownIssueCategoryAndUnknownVersionCannotInjectRawText() {
        let app = RemoteLayoutTests().makeState()
        app.connectionState = .error
        app.connectionMessage = "timeout /Users/SECRET_PATH"
        let summary = DiagnosticSummary.render(app, version: "PRIVATE_VERSION\nSECRET", os: os)
        XCTAssertTrue(summary.contains("版本：開發版"))
        XCTAssertTrue(summary.contains("問題分類：連線逾時"))
        XCTAssertFalse(summary.contains("SECRET"))
        XCTAssertFalse(summary.contains("PRIVATE_VERSION"))
    }
}

final class DiagnosticKPITests: XCTestCase {
    func snapshot(stream: UInt64) -> NetworkSnapshot {
        var value = NetworkSnapshot(
            supported: true, local_endpoint: "a", peer_endpoint: "b", rtt_ms: 1.26, rtt_age_ms: 0, remote: nil,
            report_age_ms: 0, video_mbps: 42)
        value.receiver = ReceiverPerformance(
            stream_id: stream, received_fps_milli: 30_000, painted_fps_milli: 29_500, decode_us: 0, convert_us: 0,
            paint_us: 0, width: 1920, height: 1080, overwritten_fps_milli: 0)
        return value
    }
    func testLiveStreamShowsAllFour() {
        let items = DiagnosticKPI.items(connected: true, snapshot: snapshot(stream: 7), streamID: 7, encodeMS: 3.04)
        XCTAssertEqual(items.map(\.value), ["1.3 ms", "42.0 Mbps", "29.5 fps", "3.0 ms"])
    }
    func testNoStreamOrOldStreamShowsDashes() {
        let idle = DiagnosticKPI.items(connected: true, snapshot: snapshot(stream: 7), streamID: nil, encodeMS: 0)
        XCTAssertEqual(idle.map(\.value), ["1.3 ms", "—", "—", "—"])
        let other = DiagnosticKPI.items(connected: true, snapshot: snapshot(stream: 6), streamID: 7, encodeMS: 2)
        XCTAssertEqual(other[2].value, "—", "a sample from an earlier stream is not shown")
        let offline = DiagnosticKPI.items(connected: false, snapshot: snapshot(stream: 7), streamID: 7, encodeMS: 2)
        XCTAssertEqual(offline.map(\.value).prefix(3), ["—", "—", "—"])
    }
}

