import XCTest

@testable import ShareScreenApp

final class PairingUXTests: XCTestCase {
    func testReceiverPrefersWiredAndLabelsInterfaces() {
        func adapter(_ name: String, _ kind: String, _ ip: String, _ up: Bool = true) -> NetworkAdapter {
            NetworkAdapter(id: name, name: name, kind: kind, up: up, addresses: [ip], link_speed_bps: nil)
        }
        let options = ReceiverState.interfaces(
            NetworkInventory(
                adapters: [
                    adapter("Wi-Fi", "wifi", "10.0.0.1"), adapter("Thunderbolt Bridge", "bridge", "169.254.3.4"),
                    adapter("duplicate", "other", "10.0.0.1"), adapter("down", "bridge", "169.254.2.1", false),
                    adapter("external", "ethernet", "8.8.8.8"),
                ], listeners: [], error: nil))
        XCTAssertEqual(options.map { $0.ip }, ["169.254.3.4", "10.0.0.1"])
        XCTAssertEqual(options.first?.label, "Thunderbolt Bridge · 169.254.3.4")
    }
    func testSeparateHandshakeErrorsAndReceiverCleanup() {
        let stages = ["resolve", "tcp", "tls", "capabilities"]
        let labels = stages.compactMap { WorkspaceIssue.explain("handshake-timeout:" + $0)?.title }
        XCTAssertEqual(Set(labels).count, 4)
        let app = AppState(store: ConfigStore(directory: NSTemporaryDirectory() + UUID().uuidString))
        app.receiverVisible = true
        app.hostReceiver.code = "123456"
        app.prepareForSleep()
        XCTAssertFalse(app.receiverVisible)
        XCTAssertTrue(app.hostReceiver.code.isEmpty)
        XCTAssertFalse(app.controlling)
    }
    func testPairingUsesDedicatedPortAndRejectsNonlocalTargets() {
        XCTAssertEqual(PairingBridge.endpoints(" 169.254.27.166 ")?.pair, "169.254.27.166:53002")
        XCTAssertEqual(PairingBridge.endpoints("192.168.1.20:53001")?.control, "192.168.1.20:53001")
        for address in ["8.8.8.8", "0.0.0.0", "hostname.example", "[fe80::1%en0]:53001", "192.168.1.2:0"] {
            XCTAssertNil(PairingBridge.endpoints(address))
        }
    }
    func testDiscoveryPrefersAvailableWiredLinkLocalWithoutTrustingBroadcast() {
        let device = DiscoveredWindows(
            id: "hint", name: "Windows", fingerprint: String(repeating: "b", count: 64),
            addresses: ["10.240.134.82:53001", "169.254.27.166:53001"])
        let local = NetworkInventory(
            adapters: [
                NetworkAdapter(
                    id: "bridge0", name: "Custom name", kind: "thunderbolt", up: true, addresses: ["169.254.189.35"],
                    link_speed_bps: nil)
            ], listeners: [], error: nil)
        XCTAssertEqual(device.preferredAddress(local: local), "169.254.27.166:53001")
        let app = AppState(store: ConfigStore(directory: NSTemporaryDirectory() + UUID().uuidString))
        app.localNetwork = local
        app.chooseDiscovered(device)
        XCTAssertEqual(app.remoteAddress, "169.254.27.166:53001")
        XCTAssertTrue(app.expectedFingerprint.isEmpty)
    }
    func testInvalidCodeDoesNotStartPairingOrEraseExistingPeer() {
        let app = AppState(store: ConfigStore(directory: NSTemporaryDirectory() + UUID().uuidString))
        app.expectedFingerprint = String(repeating: "a", count: 64)
        for code in ["", "12345", "1234567", "１２３４５６", "12a456"] {
            app.pairingCode = code
            app.beginQuickPair()
            XCTAssertEqual(app.pairingPhase, "idle")
            XCTAssertEqual(app.expectedFingerprint, String(repeating: "a", count: 64))
            XCTAssertEqual(app.pairingMessage, "請輸入對方顯示的六位配對碼")
        }
    }
}
