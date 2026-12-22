import XCTest

@testable import ShareScreenApp

final class NetworkDiagnosticsTests: XCTestCase {
    func adapter(_ id: String, _ kind: String, _ ip: String, up: Bool = true) -> NetworkAdapter {
        NetworkAdapter(id: id, name: id, kind: kind, up: up, addresses: [ip], link_speed_bps: nil)
    }
    func testCandidatesOnlyUseAdvertisedActiveIPv4AndOSKind() {
        let report = NetworkInventory(
            adapters: [
                adapter("Wi-Fi", "wifi", "192.168.1.20"), adapter("TB name", "other", "10.0.0.2"),
                adapter("eth", "ethernet", "169.254.2.2"), adapter("unplugged", "ethernet", "10.0.1.2", up: false),
                adapter("ipv6", "ethernet", "fe80::2%5"),
            ],
            listeners: [
                "192.168.1.20:53001", "169.254.2.2:53001", "10.0.0.2:53001", "10.0.1.2:53001", "[fe80::2%5]:53001",
                "192.168.1.21:53001",
            ], error: nil)
        XCTAssertEqual(LinkCandidate.available(report).map(\.address), ["169.254.2.2:53001", "192.168.1.20:53001"])
        let ambiguous = NetworkInventory(
            adapters: [adapter("wifi", "wifi", "192.168.1.20"), adapter("eth", "ethernet", "192.168.1.20")],
            listeners: ["192.168.1.20:53001"], error: nil)
        XCTAssertNil(ambiguous.adapter(endpoint: "192.168.1.20:53001"))
        XCTAssertTrue(LinkCandidate.available(ambiguous).isEmpty)
        let candidate = LinkCandidate.available(report)[0]
        XCTAssertFalse(
            candidate.verifiedWired(
                localEndpoint: "192.168.1.10:40000",
                inventory: NetworkInventory(
                    adapters: [adapter("wifi", "wifi", "192.168.1.10")], listeners: [], error: nil)))
        XCTAssertTrue(
            candidate.verifiedWired(
                localEndpoint: "169.254.2.1:40000",
                inventory: NetworkInventory(
                    adapters: [adapter("eth", "ethernet", "169.254.2.1")], listeners: [], error: nil)))
    }
    func testEndpointValidationAndUnknownConnectorBackwardCompatibility() throws {
        XCTAssertNil(NetworkEndpoint("example.com:53001"))
        XCTAssertNil(NetworkEndpoint("1.2.3.4:0"))
        XCTAssertNil(NetworkEndpoint("1.2.3.4:70000"))
        XCTAssertEqual(NetworkEndpoint("[fe80::2%5]:53001")?.host, "fe80::2%5")
        let legacy = Data(
            "{\"id\":\"win\",\"name\":\"Dell\",\"x\":0,\"y\":0,\"width\":1920,\"height\":1080,\"scale\":100}".utf8)
        XCTAssertNil(try JSONDecoder().decode(RemoteMonitor.self, from: legacy).connector)
    }
    func testReadOnlyNativeMacInventoryReturnsNumericAddresses() {
        let inventory = LocalNetworkInventory.read()
        XCTAssertNil(inventory.error)
        XCTAssertEqual(Set(inventory.adapters.map(\.id)).count, inventory.adapters.count)
        for a in inventory.adapters {
            for ip in a.addresses {
                let host = NetworkEndpoint.normalizedHost(ip)
                XCTAssertNotNil(NetworkEndpoint(host.contains(":") ? "[\(ip)]:53001" : "\(ip):53001"))
            }
        }
    }
    func testDifferentComputerAfterRouteSelectionIsRejectedAndManualStopClearsDiagnostics() {
        let app = RemoteLayoutTests().makeState()
        app.updateConnection(
            SessionSnapshot(state: "connected", error: nil, peer_fingerprint: "paired", monitors: []).fromSameRelease)
        app.updateConnection(
            SessionSnapshot(state: "connected", error: nil, peer_fingerprint: "other-trusted", monitors: [])
                .fromSameRelease)
        XCTAssertEqual(app.connectionState, "disconnected")
        XCTAssertTrue(app.connectionMessage.contains("身分不同"))
        app.disconnect()
        XCTAssertNil(app.networkSnapshot)
        XCTAssertTrue(app.linkCandidates.isEmpty)
        XCTAssertFalse(app.checkingLink)
    }
    func testAutomaticRecoveryPausesControlAndManualDisconnectCancelsIt() {
        let app = RemoteLayoutTests().makeState()
        let report = NetworkInventory(
            adapters: [adapter("wifi", "wifi", "192.168.1.20")], listeners: ["192.168.1.20:53001"], error: nil)
        let network = NetworkSnapshot(
            supported: true, local_endpoint: "192.168.1.10:40000", peer_endpoint: "192.168.1.20:53001", rtt_ms: 1,
            rtt_age_ms: 0, remote: report, report_age_ms: 0, video_mbps: nil)
        app.updateConnection(
            SessionSnapshot(state: "connected", error: nil, peer_fingerprint: "paired", monitors: [], network: network)
                .fromSameRelease)
        app.automaticConnection = true
        app.updateConnection(
            SessionSnapshot(
                state: "error", error: "heartbeat-timeout", peer_fingerprint: "paired", monitors: [], network: network))
        XCTAssertEqual(app.connectionState, "reconnecting")
        XCTAssertFalse(app.controlling)
        XCTAssertEqual(app.videoPhase, "off")
        app.disconnect()
        XCTAssertEqual(app.connectionState, "disconnected")
        XCTAssertNil(app.networkSnapshot)
        XCTAssertTrue(app.linkMessage.contains("取消"))
    }

}
