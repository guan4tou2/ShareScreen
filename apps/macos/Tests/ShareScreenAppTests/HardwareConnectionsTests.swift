import XCTest

@testable import ShareScreenApp

final class HardwareConnectionsTests: XCTestCase {
    func testEmptyPortCapacityIsNotShownAsNegotiatedCableSpeed() throws {
        let fixture: [String: Any] = [
            "SPThunderboltDataType": [
                [
                    "_name": "bus", "serial_number": "private-secret",
                    "receptacle_1_tag": [
                        "receptacle_id_key": "1", "receptacle_status_key": "receptacle_no_devices_connected",
                        "current_speed_key": "Up to 40 Gb/s",
                    ],
                    "_items": [
                        [
                            "device_name_key": "Windows USB4 Connection Manager", "current_speed_key": "20 Gb/s",
                            "serial_number": "private-secret",
                        ]
                    ],
                ]
            ]
        ]
        let report = HardwareReport.decode(try JSONSerialization.data(withJSONObject: fixture))
        XCTAssertNil(report.error)
        XCTAssertEqual(report.ports.count, 2)
        let empty = try XCTUnwrap(report.ports.first { $0.state == "empty" })
        XCTAssertNil(empty.speed)
        XCTAssertEqual(report.ports.first { $0.state == "connected" }?.speed, "20 Gb/s")
        XCTAssertFalse(String(describing: report).contains("private-secret"))
    }
    func testUnknownPortAndMalformedPayloadRemainUnknown() throws {
        XCTAssertNotNil(HardwareReport.decode(Data("bad".utf8)).error)
        let fixture: [String: Any] = [
            "SPThunderboltDataType": [
                [
                    "receptacle_1_tag": [
                        "receptacle_id_key": "1", "receptacle_status_key": "new_unknown_state",
                        "current_speed_key": "40 Gb/s",
                    ]
                ]
            ]
        ]
        let port = try XCTUnwrap(HardwareReport.decode(try JSONSerialization.data(withJSONObject: fixture)).ports.first)
        XCTAssertEqual(port.state, "unknown")
        XCTAssertNil(port.speed)
        XCTAssertNotNil(HardwareReport.decode(Data(repeating: 0, count: 1_048_577)).error)
    }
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
        XCTAssertTrue(LinkOverview.current(connected: true, snapshot: snapshot, local: wifi).title.contains("Wi-Fi"))
    }
    func testReadOnlyNativeHardwareHasBoundedUniqueReports() {
        let report = HardwareReader.read()
        XCTAssertNil(report.error)
        XCTAssertNotNil(report.observedAt)
        XCTAssertLessThanOrEqual(report.ports.count, 64)
        XCTAssertEqual(Set(report.ports.map(\.id)).count, report.ports.count)
    }
}
