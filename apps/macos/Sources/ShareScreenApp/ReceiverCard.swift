import AppKit
import SwiftUI

@_silgen_name("ss_host_action")
private func ss_host_action(_ dir: UnsafePointer<CChar>, _ request: UnsafePointer<CChar>) -> UnsafeMutablePointer<
    CChar
>?

final class ReceiverState: ObservableObject {
    @Published var address = ""
    @Published var labels: [String: String] = [:]
    @Published var addresses: [String] = []
    @Published var peers: [String] = []
    @Published var selected = ""
    @Published var phase = "idle"
    @Published var message = ""
    @Published var code = ""
    @Published var request = ""
    @Published var name = ""
    private var timer: Timer?
    private var directory = ""
    private var advertisement: NetService?
    private let input = ReverseInput()
    private func action(_ op: String, _ args: [String: Any] = [:]) -> [String: Any] {
        var value = args
        value["op"] = op
        guard let data = try? JSONSerialization.data(withJSONObject: value),
            let pointer = directory.withCString({ dir in
                String(decoding: data, as: UTF8.self).withCString { ss_host_action(dir, $0) }
            })
        else { return ["error": "接收服務無法使用"] }
        defer { ss_session_string_free(pointer) }
        return (try? JSONSerialization.jsonObject(with: Data(String(cString: pointer).utf8))) as? [String: Any] ?? [
            "error": "接收服務回應無效"
        ]
    }
    static func interfaces(_ network: NetworkInventory) -> [(ip: String, label: String)] {
        var rows: [(ip: String, label: String, priority: Int)] = []
        for adapter in network.adapters where adapter.up {
            let wired = ["thunderbolt", "ethernet", "bridge"].contains(adapter.kind)
            for ip in adapter.addresses where !ip.hasPrefix("127.") && PairingBridge.endpoints(ip) != nil {
                let priority = wired && ip.hasPrefix("169.254.") ? 0 : (adapter.kind == "wifi" ? 1 : (wired ? 2 : 3))
                let name = String(adapter.name.prefix(24))
                rows.append((ip, "\(name) · \(ip)", priority))
            }
        }
        var seen = Set<String>()
        return rows.sorted { ($0.priority, $0.ip) < ($1.priority, $1.ip) }.filter { seen.insert($0.ip).inserted }.map {
            ($0.ip, $0.label)
        }
    }
    func prepare(_ app: AppState) {
        directory = app.session.directory
        let options = Self.interfaces(LocalNetworkInventory.read())
        labels = Dictionary(uniqueKeysWithValues: options.map { ($0.ip, $0.label) })
        addresses = options.map { $0.ip }
        if !addresses.contains(address) { address = addresses.first ?? "" }
        peers = action("list")["peers"] as? [String] ?? []
        if !peers.contains(selected) { selected = peers.count == 1 ? peers[0] : "" }
    }
    func stop() {
        timer?.invalidate()
        timer = nil
        input.finish()
        advertisement?.stop()
        advertisement = nil
        if phase != "idle" { _ = action("stop") }
        phase = "idle"
        request = ""
        code = ""
        name = ""
        message = ""
    }
    func revoke(_ app: AppState) {
        let peer = selected
        if peer == app.expectedFingerprint {
            app.revokePeer()
        } else if let error = action("revoke", ["peer": peer])["error"] as? String {
            message = error
            return
        }
        prepare(app)
    }
    func decide(_ allow: Bool) {
        if let error = action(allow ? "allow" : "deny", ["request": request])["error"] as? String { message = error }
        request = ""
    }
    func begin(_ app: AppState, pair: Bool) {
        guard !address.isEmpty, phase == "idle", !app.controlling, app.connectionState != "connected" else { return }
        app.disconnect()
        app.receiverVisible = true
        let identity = app.session.identity()
        guard let fp = identity["fingerprint"] as? String else {
            message = "無法載入本機身分"
            return
        }
        let bounds = CGDisplayBounds(CGMainDisplayID())
        if !pair && !AXIsProcessTrusted() {
            message = "請先在系統設定允許 ShareScreen 輔助使用"
            return
        }
        let reply = action(
            pair ? "pair" : "start",
            ["address": address, "peer": selected, "width": Int(bounds.width), "height": Int(bounds.height)])
        if let error = reply["error"] as? String {
            message = error
            return
        }
        phase = pair ? "offering" : "waiting"
        let service = NetService(
            domain: "local.", type: "_sharescreen._tcp.", name: Host.current().localizedName ?? "Mac", port: 53001)
        service.setTXTRecord(NetService.data(fromTXTRecord: ["fp": Data(fp.utf8)]))
        service.publish()
        advertisement = service
        if !pair {
            guard
                input.start(
                    app.session, bounds: bounds, source: { [weak self] in self?.events() ?? [] },
                    stop: { [weak self] in self?.stop() })
            else {
                stop()
                message = "無法建立緊急停止快捷鍵"
                return
            }
            message = "等待主控端連線，兩分鐘內有效"
            return
        }
        let t = Timer(timeInterval: 0.25, repeats: true) { [weak self, weak app] _ in
            guard let self, let app else { return }
            let r = self.action("poll")
            self.code = r["code"] as? String ?? ""
            self.name = r["peer_name"] as? String ?? ""
            self.request = r["phase"] as? String == "pending" ? r["request_id"] as? String ?? "" : ""
            let text = r["message"] as? String ?? r["error"] as? String ?? ""
            if ["complete", "closed"].contains(r["phase"] as? String ?? "") || r["error"] != nil {
                self.stop()
                self.prepare(app)
                if let peer = r["peer_fingerprint"] as? String { self.selected = peer }
            }
            self.message = text
        }
        timer = t
        RunLoop.main.add(t, forMode: .common)
    }
    private func events() -> [[Int]] {
        guard AXIsProcessTrusted() else {
            stop()
            message = "輔助使用權限已關閉"
            return []
        }
        let r = action("poll")
        if let error = r["error"] as? String {
            stop()
            message = error
            return []
        }
        if r["phase"] as? String == "connected" && phase != "connected" {
            phase = "connected"
            message = "對方正在控制這台 Mac 的主螢幕"
            advertisement?.stop()
        }
        return r["events"] as? [[Int]] ?? []
    }
}

struct ReceiverCard: View {
    @ObservedObject var app: AppState
    @ObservedObject var host: ReceiverState
    @State private var confirm = false
    @State private var revoke = false
    var body: some View {
        DashboardCard {
            HStack {
                Label("接受控制", systemImage: "keyboard").font(.headline)
                Spacer()
                Button("返回主控") { app.disconnect() }
            }
            if host.phase == "idle" {
                HStack {
                    Picker("本機位址", selection: $host.address) {
                        if host.addresses.isEmpty { Text("無可用位址").tag("") }
                        ForEach(host.addresses, id: \.self) { Text(host.labels[$0] ?? $0).tag($0) }
                    }
                    Button("重新整理") { host.prepare(app) }
                    Button("顯示配對碼") { host.begin(app, pair: true) }.disabled(host.address.isEmpty)
                }
                if host.addresses.isEmpty { Hint("請連接有線網路或 Wi-Fi，再按重新整理。") }
                if !host.peers.isEmpty {
                    Picker("已配對裝置", selection: $host.selected) {
                        Text("選擇裝置").tag("")
                        ForEach(host.peers, id: \.self) { Text("裝置 · " + String($0.prefix(16))).tag($0) }
                    }
                    HStack {
                        Button("接受本次控制") { confirm = true }.buttonStyle(.borderedProminent).disabled(
                            host.selected.isEmpty || host.address.isEmpty
                        )
                        .confirmationDialog("允許所選裝置操作主螢幕？", isPresented: $confirm, titleVisibility: .visible) {
                            Button("僅允許本次") { host.begin(app, pair: false) }
                        } message: {
                            Text("裝置 " + host.selected + "。允許後請勿開啟敏感資料。")
                        }
                        Button("撤銷配對", role: .destructive) { revoke = true }.disabled(host.selected.isEmpty)
                            .confirmationDialog("撤銷所選裝置的信任？", isPresented: $revoke, titleVisibility: .visible) {
                                Button("撤銷", role: .destructive) { host.revoke(app) }
                            }
                    }
                }
                Hint("先在主控端輸入上方位址和配對碼。配對後再允許本次控制，對方即可連線。")
            } else {
                Text("本機位址  " + host.address).textSelection(.enabled)
                if !host.code.isEmpty { Text(host.code).font(.system(.largeTitle, design: .monospaced)) }
                if !host.request.isEmpty {
                    HStack {
                        Text(host.name)
                        Button("允許配對") { host.decide(true) }
                        Button("拒絕") { host.decide(false) }
                    }
                }
                Button("停止並釋放輸入") { host.stop() }
            }
            if !host.message.isEmpty { Text(host.message) }
            Hint("Ctrl＋Option＋Escape 可緊急停止。只接收鍵鼠，不共享畫面或剪貼簿。")
        }
    }
}
