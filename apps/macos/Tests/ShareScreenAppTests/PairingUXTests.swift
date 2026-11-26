import XCTest

@testable import ShareScreenApp

final class PairingUXTests: XCTestCase {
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
            XCTAssertEqual(app.pairingMessage, "請輸入 Windows 顯示的六位配對碼")
        }
    }
}
