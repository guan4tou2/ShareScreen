import XCTest

@testable import ShareScreenApp

final class DiagnosticSummaryTests: XCTestCase {
    private let os = OperatingSystemVersion(majorVersion: 27, minorVersion: 0, patchVersion: 1)
    func testSummaryNeverCopiesIdentityCodesNamesPathsOrRawErrors() {
        let app = RemoteLayoutTests().makeState()
        app.expectedFingerprint = "SECRET_PIN"
        app.ownFingerprint = "SECRET_LOCAL_PIN"
        app.pairingCode = "123456"
        app.peerCertificate = "/Users/PRIVATE_PERSON/secret.pem"
        app.pairingMessage = "SECRET_PAIRING"
        app.statusMessage = "TYPED_INPUT"
        app.connectionState = "error"
        app.connectionMessage = "-----BEGIN PRIVATE KEY----- SECRET_KEY"
        app.videoPhase = "error"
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
        app.connectionState = "connected"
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
        XCTAssertTrue(summary.contains("Windows 螢幕：尚未連線，未確認"))
        XCTAssertFalse(summary.contains("3111×1999"))
        XCTAssertFalse(summary.contains("Mac 螢幕 2"))
        XCTAssertTrue(summary.contains("Mac 螢幕：目前未取得原生資訊"))
    }
    func testConnectedSummaryUsesNumericEndpointsAndOnlyFreshFiniteMetrics() {
        let app = RemoteLayoutTests().makeState()
        app.connectionState = "connected"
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
        app.connectionState = "error"
        app.connectionMessage = "timeout /Users/SECRET_PATH"
        let summary = DiagnosticSummary.render(app, version: "PRIVATE_VERSION\nSECRET", os: os)
        XCTAssertTrue(summary.contains("版本：開發版"))
        XCTAssertTrue(summary.contains("問題分類：連線逾時"))
        XCTAssertFalse(summary.contains("SECRET"))
        XCTAssertFalse(summary.contains("PRIVATE_VERSION"))
    }
}
