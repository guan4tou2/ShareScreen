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
