import Foundation

struct HardwarePort: Identifiable, Equatable {
    let id: String, name: String, state: String, speed: String?
    var statusLabel: String { state == "connected" ? "系統偵測到裝置" : state == "empty" ? "未偵測到裝置" : "狀態未確認" }
}
struct HardwareReport: Equatable {
    var ports: [HardwarePort] = []
    var error: String? = nil
    var observedAt: Date? = nil
    static func decode(_ data: Data, now: Date = Date()) -> Self {
        guard data.count <= 1_048_576, let root = (try? JSONSerialization.jsonObject(with: data)) as? [String: Any]
        else {
            return Self(error: "系統連接資訊格式無法讀取", observedAt: now)
        }
        var ports: [HardwarePort] = []
        func label(_ value: Any?) -> String? {
            guard let raw = value as? String, !raw.isEmpty else { return nil }
            return String(raw.filter { !$0.isNewline && !$0.isASCIIControl }.prefix(96))
        }
        func walk(_ node: [String: Any], path: String, depth: Int) {
            guard depth < 8, ports.count < 64 else { return }
            // Only whitelisted fields enter the app; never retain serials, UUIDs or raw JSON.
            for (key, value) in node.sorted(by: { $0.key < $1.key }) where key.hasPrefix("receptacle_") {
                guard let port = value as? [String: Any] else { continue }
                let raw = port["receptacle_status_key"] as? String ?? ""
                let state =
                    raw == "receptacle_no_devices_connected"
                    ? "empty"
                    : raw == "receptacle_connected" || raw == "receptacle_devices_connected" ? "connected" : "unknown"
                let number = label(port["receptacle_id_key"]) ?? "?"
                let speed = state == "connected" ? label(port["current_speed_key"]) : nil
                ports.append(
                    HardwarePort(id: path + "/" + key, name: "Thunderbolt／USB4 埠 \(number)", state: state, speed: speed)
                )
            }
            if let items = node["_items"] as? [[String: Any]] {
                for (i, item) in items.enumerated() {
                    if let name = label(item["device_name_key"] ?? item["_name"]), ports.count < 64 {
                        ports.append(
                            HardwarePort(
                                id: path + "/device-\(i)", name: name, state: "connected",
                                speed: label(item["current_speed_key"] ?? item["speed"])))
                    }
                    walk(item, path: path + "/\(i)", depth: depth + 1)
                }
            }
        }
        for category in ["SPThunderboltDataType", "SPUSBDataType"] {
            for (i, node) in ((root[category] as? [[String: Any]]) ?? []).enumerated() {
                walk(node, path: category + "/\(i)", depth: 0)
            }
        }
        return Self(ports: ports, observedAt: now)
    }
}
private extension Character {
    var isASCIIControl: Bool { unicodeScalars.contains { $0.value < 32 || $0.value == 127 } }
}

/// Runs only on explicit refresh/window opening, off the main thread, with a
/// ten-second deadline and a bounded temporary output file. No LAN scanning.
enum HardwareReader {
    static func read() -> HardwareReport {
        let directory = FileManager.default.temporaryDirectory.appendingPathComponent(
            "ShareScreen-ports-" + UUID().uuidString)
        do {
            try FileManager.default.createDirectory(
                at: directory, withIntermediateDirectories: false, attributes: [.posixPermissions: 0o700])
            defer { try? FileManager.default.removeItem(at: directory) }
            let output = directory.appendingPathComponent("report.json")
            _ = FileManager.default.createFile(
                atPath: output.path, contents: nil, attributes: [.posixPermissions: 0o600])
            let file = try FileHandle(forWritingTo: output)
            defer { try? file.close() }
            let process = Process()
            process.executableURL = URL(fileURLWithPath: "/usr/sbin/system_profiler")
            process.arguments = ["-json", "SPThunderboltDataType", "SPUSBDataType", "-detailLevel", "mini"]
            process.standardOutput = file
            process.standardError = FileHandle.nullDevice
            try process.run()
            let until = Date().addingTimeInterval(10)
            while process.isRunning {
                let size = (try? output.resourceValues(forKeys: [.fileSizeKey]).fileSize) ?? 0
                if Date() > until || size > 1_048_576 {
                    process.terminate()
                    return HardwareReport(error: "系統偵測逾時，請稍後重新偵測", observedAt: Date())
                }
                Thread.sleep(forTimeInterval: 0.05)
            }
            guard process.terminationStatus == 0 else { return HardwareReport(error: "系統未能提供連接資訊", observedAt: Date()) }
            return HardwareReport.decode(try Data(contentsOf: output))
        } catch { return HardwareReport(error: "無法讀取本機連接資訊", observedAt: Date()) }
    }
}

struct LinkOverview {
    let title: String, detail: String
    static func current(connected: Bool, snapshot: NetworkSnapshot?, local: NetworkInventory) -> Self {
        guard connected, let snapshot else {
            let wired = local.adapters.contains {
                $0.up && ["ethernet", "thunderbolt"].contains($0.kind) && !$0.addresses.isEmpty
            }
            return Self(
                title: wired ? "有線介面已有位址，尚未連線" : "尚未建立共享連線", detail: "插入線材後仍需網路位址、Windows 共享及加密連線；不依線材外形判斷實際路徑。")
        }
        let a = local.adapter(endpoint: snapshot.local_endpoint)
        let b = snapshot.remote?.adapter(endpoint: snapshot.peer_endpoint)
        let fresh = (snapshot.report_age_ms ?? .max) <= 15_000
        let localWired = a.map { $0.up && ["ethernet", "thunderbolt"].contains($0.kind) } ?? false
        let remoteWired = b.map { $0.up && ["ethernet", "thunderbolt"].contains($0.kind) } ?? false
        if fresh && localWired && remoteWired {
            return Self(title: "目前透過有線網路共享", detail: "兩端連線位址已對應至啟用的有線介面。協商速度與實際影像速率不同。")
        }
        if a?.kind == "wifi" || (fresh && b?.kind == "wifi") {
            return Self(title: "目前透過 Wi-Fi 共享", detail: "即使 USB-C 線仍插著，目前這條共享連線並未確認兩端都走有線。")
        }
        if a?.kind == "bridge" {
            return Self(
                title: "目前透過 Mac 橋接網路共享", detail: "實際連線已對應 Mac 橋接介面；請搭配下方實體連接資訊確認線路，不單憑橋接名稱推定 Thunderbolt 或線材規格。")
        }
        return Self(title: "共享已連線，介面類型尚未確認", detail: "等待兩端最新介面資料；不將未知或過期資料判為有線。")
    }
}
