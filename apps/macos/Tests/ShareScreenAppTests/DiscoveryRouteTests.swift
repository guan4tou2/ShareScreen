import XCTest

@testable import ShareScreenApp

final class DiscoveryRouteTests: XCTestCase {
    func device() -> DiscoveredWindows {
        DiscoveredWindows(
            id: "test", name: "Test Windows", fingerprint: String(repeating: "a", count: 64),
            addresses: ["10.240.134.82:53001", "169.254.27.166:53001", "172.26.112.1:53001"])
    }
    func inventory(kind: String, up: Bool = true, ip: String = "169.254.189.35") -> NetworkInventory {
        NetworkInventory(
            adapters: [
                NetworkAdapter(
                    id: "bridge0", name: "Label is not a protocol", kind: kind, up: up, addresses: [ip],
                    link_speed_bps: nil)
            ], listeners: [], error: nil)
    }
    func testActiveMacBridgePrefersAdvertisedDirectLinkBeforeUnreachableWifi() {
        XCTAssertEqual(device().preferredAddress(local: inventory(kind: "bridge")), "169.254.27.166:53001")
    }
    func testInactiveOrUnaddressedBridgeDoesNotOverrideExistingOrder() {
        XCTAssertEqual(device().preferredAddress(local: inventory(kind: "bridge", up: false)), "10.240.134.82:53001")
        XCTAssertEqual(
            device().preferredAddress(local: inventory(kind: "bridge", ip: "fe80::1%bridge0")), "10.240.134.82:53001")
        XCTAssertEqual(device().preferredAddress(local: inventory(kind: "other")), "10.240.134.82:53001")
    }
    func testFallbackUsesSameOrderAndDoesNotInventOrDropEndpoints() {
        let preferred = device().preferredAddresses(local: inventory(kind: "bridge"))
        XCTAssertEqual(preferred, ["169.254.27.166:53001", "10.240.134.82:53001", "172.26.112.1:53001"])
        XCTAssertEqual(Set(preferred), Set(device().addresses))
        XCTAssertEqual(preferred.first(where: { $0 != "169.254.27.166:53001" }), "10.240.134.82:53001")
        XCTAssertEqual(device().preferredAddress(local: inventory(kind: "ethernet")), preferred.first)
    }
    func testSuccessfulManualConnectionClearsOldDisconnectInstruction() {
        let app = RemoteLayoutTests().makeState()
        app.disconnect()
        XCTAssertTrue(app.linkMessage.contains("已停止連線"))
        app.updateConnection(
            SessionSnapshot(state: "connected", error: nil, peer_fingerprint: "peer", monitors: []).fromSameRelease)
        XCTAssertTrue(app.linkMessage.contains("已建立安全連線"))
        XCTAssertFalse(app.linkMessage.contains("已停止連線"))
    }
}

/// Addresses from the 2026-12-23 hardware run: Windows advertised Hyper-V and VMware adapters as
/// wired, and the Mac reached Windows through a USB4 cable on its Thunderbolt Bridge.
final class RecoveryRouteTests: XCTestCase {
    private func adapter(_ id: String, _ kind: String, _ addresses: [String], up: Bool = true) -> NetworkAdapter {
        NetworkAdapter(id: id, name: id, kind: kind, up: up, addresses: addresses, link_speed_bps: nil)
    }
    private func mac(cable: Bool = true) -> NetworkInventory {
        NetworkInventory(
            adapters: [
                adapter("bridge0", "bridge", cable ? ["169.254.88.229", "fe80::1%bridge0"] : ["fe80::1%bridge0"]),
                adapter("en0", "wifi", ["10.240.134.5"]),
                adapter("bridge100", "other", ["192.168.139.3"]),
            ], listeners: [], error: nil)
    }
    private var windows: [LinkCandidate] {
        let wired = adapter("eth", "ethernet", [])
        let wifi = adapter("wifi", "wifi", [])
        return ["169.254.27.166", "172.18.112.1", "172.19.176.1", "192.168.123.1", "192.168.19.1"].map {
            LinkCandidate(address: $0 + ":53001", adapter: wired)
        } + [LinkCandidate(address: "10.240.134.82:53001", adapter: wifi)]
    }

    func testAStalledCableIsRetriedFirstAndUnreachableAdaptersLast() {
        let order = LinkCandidate.retryOrder(
            windows, failed: "169.254.27.166:53001", denied: ["169.254.27.166:53001": .distantFuture], local: mac()
        ).map(\.address)
        XCTAssertEqual(order.prefix(2), ["169.254.27.166:53001", "10.240.134.82:53001"])
        XCTAssertEqual(order.count, 6)
    }

    func testAPulledCableGoesLastAndWiFiComesFirst() {
        let order = LinkCandidate.retryOrder(
            windows, failed: "169.254.27.166:53001", denied: [:], local: mac(cable: false)
        ).map(\.address)
        XCTAssertEqual(order.first, "10.240.134.82:53001")
        XCTAssertEqual(order.last, "169.254.27.166:53001")
    }

    func testTheThunderboltBridgeCountsAsWired() {
        let cable = windows[0]
        XCTAssertTrue(cable.verifiedWired(localEndpoint: "169.254.88.229:50000", inventory: mac()))
        XCTAssertFalse(cable.verifiedWired(localEndpoint: "10.240.134.5:50000", inventory: mac()))
        XCTAssertFalse(mac().wiredEndpoint("192.168.139.3:50000"))
        XCTAssertFalse(mac().likelyReachable("172.18.112.1:53001"))
        XCTAssertTrue(mac().likelyReachable("10.240.134.82:53001"))
    }
}

final class CandidateGroupTests: XCTestCase {
    func testUnreachableAdaptersAreGroupedAfterTheOnesThisMacCanReach() {
        func adapter(_ id: String, _ kind: String, _ addresses: [String]) -> NetworkAdapter {
            NetworkAdapter(id: id, name: id, kind: kind, up: true, addresses: addresses, link_speed_bps: nil)
        }
        let directory = NSTemporaryDirectory() + UUID().uuidString
        defer { try? FileManager.default.removeItem(atPath: directory) }
        let app = AppState(store: ConfigStore(directory: directory), demoProvider: { "{}" })
        app.localNetwork = NetworkInventory(
            adapters: [adapter("bridge0", "bridge", ["169.254.88.229"]), adapter("en0", "wifi", ["10.240.134.5"])],
            listeners: [], error: nil)
        let remote = NetworkInventory(
            adapters: [
                adapter("usb4", "ethernet", ["169.254.27.166"]), adapter("hyperv", "ethernet", ["172.18.112.1"]),
                adapter("vmnet8", "ethernet", ["192.168.123.1"]), adapter("wifi", "wifi", ["10.240.134.82"]),
            ],
            listeners: ["169.254.27.166:53001", "172.18.112.1:53001", "192.168.123.1:53001", "10.240.134.82:53001"],
            error: nil)
        app.networkSnapshot = NetworkSnapshot(
            supported: true, local_endpoint: "10.240.134.5:50000", peer_endpoint: "10.240.134.82:53001", rtt_ms: 8,
            rtt_age_ms: 0, remote: remote, report_age_ms: 0, video_mbps: nil)
        let groups = app.groupedLinkCandidates
        XCTAssertEqual(Set(groups.likely.map(\.address)), ["169.254.27.166:53001", "10.240.134.82:53001"])
        XCTAssertEqual(Set(groups.other.map(\.address)), ["172.18.112.1:53001", "192.168.123.1:53001"])
    }
}

/// Reconnection races every distinct address once per round (Happy Eyeballs); the session crate
/// runs the race itself (crates/sharescreen-session/tests/network_diagnostics.rs).
final class RecoveryRaceTests: XCTestCase {
    private func path(_ address: String, _ kind: String) -> LinkCandidate {
        LinkCandidate(
            address: address,
            adapter: NetworkAdapter(
                id: address, name: kind, kind: kind, up: true, addresses: [], link_speed_bps: nil))
    }
    func testARoundRacesEachAddressOnceAndKeepsRepeatsForLater() {
        let wifi = path("192.168.1.9:53001", "wifi")
        let cable = path("169.254.3.4:53001", "other")
        let list = [wifi, cable, wifi, wifi]
        let round = LinkCandidate.raceRound(list)
        XCTAssertEqual(round.map(\.address), [wifi.address, cable.address])
        XCTAssertEqual(LinkCandidate.afterRound(list, raced: round).map(\.address), [wifi.address, wifi.address])
        XCTAssertEqual(LinkCandidate.raceRound((0..<12).map { path("10.0.0.\($0):53001", "wifi") }).count, 8)
    }
    func testWiredMeansAWiredAdapterOrALinkLocalAddress() throws {
        XCTAssertTrue(path("10.0.0.2:53001", "ethernet").wired)
        XCTAssertTrue(path("169.254.3.4:53001", "other").wired)
        XCTAssertFalse(path("192.168.1.9:53001", "wifi").wired)
        let json = LinkCandidate.raceJSON([path("10.0.0.2:53001", "thunderbolt"), path("192.168.1.9:53001", "wifi")])
        let items = try XCTUnwrap(JSONSerialization.jsonObject(with: Data(json.utf8)) as? [[String: Any]])
        XCTAssertEqual(items.map { $0["address"] as? String }, ["10.0.0.2:53001", "192.168.1.9:53001"])
        XCTAssertEqual(items.map { $0["wired"] as? Bool }, [true, false])
    }
}

final class PeerDisplayNameTests: XCTestCase {
    func testAReportedNameFillsOnlyAnUnnamedDevice() throws {
        XCTAssertEqual(AppState.adoptedName(current: "", reported: "書桌 Windows"), "書桌 Windows")
        XCTAssertNil(AppState.adoptedName(current: "我的電腦", reported: "DESKTOP-1"))
        XCTAssertNil(AppState.adoptedName(current: "", reported: nil))
        XCTAssertNil(AppState.adoptedName(current: "", reported: ""))
        let snapshot = try JSONDecoder().decode(
            SessionSnapshot.self,
            from: Data(
                #"{"state":"connected","error":null,"peer_fingerprint":null,"monitors":[],"peer_display_name":"MacBook Pro"}"#
                    .utf8))
        XCTAssertEqual(snapshot.peer_display_name, "MacBook Pro")
        let old = try JSONDecoder().decode(
            SessionSnapshot.self,
            from: Data(#"{"state":"connected","error":null,"peer_fingerprint":null,"monitors":[]}"#.utf8))
        XCTAssertNil(old.peer_display_name)
    }
}
