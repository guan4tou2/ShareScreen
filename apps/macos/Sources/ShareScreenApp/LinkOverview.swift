import Foundation

/// Which path the shared connection takes, from the network interfaces both sides report
/// (wired, Wi-Fi or bridge). Cables and ports are not scanned.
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
            return Self(title: "目前透過 Wi-Fi 共享", detail: "目前為 Wi-Fi，改接 USB4／Thunderbolt 或乙太網路線可降低延遲。")
        }
        if a?.kind == "bridge" {
            return Self(
                title: "目前透過 Mac 橋接網路共享", detail: "實際連線已對應 Mac 橋接介面；不單憑橋接名稱推定 Thunderbolt 或線材規格。")
        }
        return Self(title: "共享已連線，介面類型尚未確認", detail: "等待兩端最新介面資料；不將未知或過期資料判為有線。")
    }
}
