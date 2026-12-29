import XCTest

@testable import ShareScreenApp

final class LinkOverviewTests: XCTestCase {
    func testActualRouteNeedsBothActiveAdaptersAndFreshAuthenticatedReport() {
        func a(_ kind: String, _ ip: String) -> NetworkAdapter {
            NetworkAdapter(
                id: ip, name: "USB4 label does not define kind", kind: kind, up: true, addresses: [ip],
                link_speed_bps: nil)
        }
        let local = NetworkInventory(adapters: [a("ethernet", "169.254.1.1")], listeners: [], error: nil)
        let remote = NetworkInventory(adapters: [a("ethernet", "169.254.1.2")], listeners: [], error: nil)
        var snapshot = NetworkSnapshot(
            supported: true, local_endpoint: "169.254.1.1:40000", peer_endpoint: "169.254.1.2:53001", rtt_ms: nil,
            rtt_age_ms: nil, remote: remote, report_age_ms: 0, video_mbps: nil)
        XCTAssertTrue(LinkOverview.current(connected: true, snapshot: snapshot, local: local).title.contains("透過有線"))
        snapshot = NetworkSnapshot(
            supported: true, local_endpoint: "169.254.1.1:40000", peer_endpoint: "169.254.1.2:53001", rtt_ms: nil,
            rtt_age_ms: nil, remote: remote, report_age_ms: 20_000, video_mbps: nil)
        XCTAssertFalse(LinkOverview.current(connected: true, snapshot: snapshot, local: local).title.contains("透過有線"))
        XCTAssertFalse(LinkOverview.current(connected: false, snapshot: snapshot, local: local).title.contains("透過有線"))
        let wifi = NetworkInventory(adapters: [a("wifi", "169.254.1.1")], listeners: [], error: nil)
        let overWiFi = LinkOverview.current(connected: true, snapshot: snapshot, local: wifi)
        XCTAssertTrue(overWiFi.title.contains("Wi-Fi"))
        XCTAssertTrue(overWiFi.detail.contains("降低延遲"))
    }
}
