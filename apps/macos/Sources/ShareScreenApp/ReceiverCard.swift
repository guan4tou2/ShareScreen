import AppKit
import ShareScreenFFI
import SwiftUI

final class ReceiverState: ObservableObject {
    @Published var address = ""
    @Published var labels: [String: String] = [:]
    @Published var addresses: [String] = []
    @Published var peers: [String] = []
    @Published var selected = ""
    @Published var phase = "idle"
    /// The controller sent input in the last few seconds.
    @Published var controlling = false
    var menuStatus: String? {
        switch phase {
        case "idle": return nil
        case "waiting": return "接收端，等待連線"
        case "connected": return "接收端，對方已連線"
        default: return "配對中"
        }
    }
    @Published var message = ""
    @Published var code = "" {
        didSet { if code != oldValue { codeShownAt = code.isEmpty ? nil : Date() } }
    }
    /// When the current code appeared; codes last two minutes.
    @Published var codeShownAt: Date?
    @Published var request = ""
    @Published var name = ""
    @Published var video = false
    /// Waiting for any paired computer (0.15) instead of one selected for two minutes.
    @Published var standby = false
    /// The computer whose standby connection waits for an answer.
    @Published var standbyRequest = ""
    /// A standby setting changed during a session: restart standby with it once the session ends.
    var restartAfterSession: (() -> Void)?
    /// Idle, or in standby with nobody connected: pairing and device changes may go ahead.
    var free: Bool { phase == "idle" || standby && phase == "waiting" }
    /// Tells the app when a standby session starts (true) or ends (false).
    var onControl: ((Bool) -> Void)?
    private var viewer: WindowsViewer?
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
                rows.append((ip, "\(name)，\(ip)", priority))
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
        viewer?.close()
        viewer = nil
        video = false
        timer?.invalidate()
        timer = nil
        input.finish()
        controlling = false
        advertisement?.stop()
        advertisement = nil
        if phase != "idle" { _ = action("stop") }
        if phase == "connected" { onControl?(false) }
        standby = false
        standbyRequest = ""
        restartAfterSession = nil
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
    /// Starts standby on every address this Mac offers. False (with a message) when it cannot.
    @discardableResult func startStandby(_ app: AppState) -> Bool {
        guard phase == "idle" else { return false }
        prepare(app)
        guard !peers.isEmpty, !addresses.isEmpty else { return false }
        guard AXIsProcessTrusted() else {
            message = "允許輔助使用後，已配對的電腦才能連入控制"
            return false
        }
        let bounds = CGDisplayBounds(CGMainDisplayID())
        let reply = action(
            "standby",
            [
                "addresses": addresses, "approve": app.standbyMode == .auto ? "auto" : "ask",
                "video": app.standbyVideo, "width": Int(bounds.width), "height": Int(bounds.height),
            ])
        if let error = reply["error"] as? String {
            message = error
            return false
        }
        phase = "waiting"
        standby = true
        video = app.standbyVideo
        onControl = { [weak app] on in app?.receiverVisible = on }
        if let fp = app.session.identity()["fingerprint"] as? String, let first = addresses.first {
            advertise(fingerprint: fp, address: first)
        }
        guard
            input.start(
                bounds: bounds, source: { [weak self] in self?.events() ?? [] },
                stop: { [weak self] in self?.stop() })
        else {
            stop()
            message = "無法建立緊急停止快捷鍵"
            return false
        }
        if video { viewer = WindowsViewer() }
        message = ""
        return true
    }
    /// Answers the computer asking to control this Mac; an allowed one gets in on its next try.
    func answer(_ allow: Bool) {
        let peer = standbyRequest
        standbyRequest = ""
        if let error = action(allow ? "allow" : "deny", ["peer": peer])["error"] as? String { message = error }
    }
    private func advertise(fingerprint fp: String, address: String) {
        let service = NetService(
            domain: "local.", type: "_sharescreen._tcp.", name: Host.current().localizedName ?? "Mac", port: 53001)
        service.setTXTRecord(
            NetService.data(fromTXTRecord: ["fp": Data(fp.utf8), "ip": Data(address.utf8), "os": Data("macos".utf8)]))
        service.publish()
        advertisement = service
    }
    func decide(_ allow: Bool) {
        if let error = action(allow ? "allow" : "deny", ["request": request])["error"] as? String { message = error }
        request = ""
    }
    func begin(_ app: AppState, pair: Bool) {
        guard !address.isEmpty, phase == "idle", !app.controlling, app.connectionState != .connected else { return }
        let requestedVideo = video && !pair
        app.disconnect()
        video = requestedVideo
        // Showing a code only pairs; it does not switch this Mac to accepting control.
        if !pair { app.receiverVisible = true }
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
            [
                "video": video, "address": address, "peer": selected, "width": Int(bounds.width),
                "height": Int(bounds.height),
            ])
        if let error = reply["error"] as? String {
            message = error
            return
        }
        phase = pair ? "offering" : "waiting"
        advertise(fingerprint: fp, address: address)
        if !pair {
            guard
                input.start(
                    bounds: bounds, source: { [weak self] in self?.events() ?? [] },
                    stop: { [weak self] in self?.stop() })
            else {
                stop()
                message = "無法建立緊急停止快捷鍵"
                return
            }
            if video { viewer = WindowsViewer() }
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
                let name = Self.deviceName(self.name)
                self.stop()
                self.prepare(app)
                if let peer = r["peer_fingerprint"] as? String {
                    self.selected = peer
                    if r["phase"] as? String == "complete" { app.rememberPairedPeer(peer, name: name) }
                }
                app.resumeStandby()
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
        if controlling != input.active { controlling = input.active }
        if let viewer {
            viewer.presentation = WindowsViewer.Presentation.forController(platform: r["peer_platform"] as? String)
        }
        let request = r["request"] as? String ?? ""
        if standbyRequest != request { standbyRequest = request }
        if r["phase"] as? String == "connected" && phase != "connected" {
            phase = "connected"
            message = "對方正在控制這台 Mac 的主螢幕。單按 Shift 或 Caps Lock 切換 Mac 的 ABC／注音。"
            if !standby { advertisement?.stop() }
            onControl?(true)
        } else if standby && r["phase"] as? String == "waiting" && phase == "connected" {
            // The session ended; standby waits for the next one.
            phase = "waiting"
            message = ""
            onControl?(false)
            if let restart = restartAfterSession {
                restartAfterSession = nil
                DispatchQueue.main.async(execute: restart)
            }
        }
        if let viewer, !viewer.poll() {
            stop()
            message = "已關閉畫面或收到無效影格"
            return []
        }
        return r["events"] as? [[Int]] ?? []
    }
}

struct ReceiverCard: View {
    @ObservedObject var app: AppState
    @ObservedObject var host: ReceiverState
    @State private var confirm = false
    var body: some View {
        DashboardCard {
            HStack {
                Label("本機共享", systemImage: "keyboard").font(.headline)
                Spacer()
                if host.phase != "idle" { Button(WorkspaceUI.stopSharing) { host.stop() } }
            }
            if host.phase == "idle" {
                HStack {
                    Picker("本機位址", selection: $host.address) {
                        if host.addresses.isEmpty { Text("無可用位址").tag("") }
                        ForEach(host.addresses, id: \.self) { Text(host.labels[$0] ?? $0).tag($0) }
                    }
                    Button(WorkspaceUI.refresh) { host.prepare(app) }
                    Button(WorkspaceUI.showCode) { host.begin(app, pair: true) }.disabled(host.address.isEmpty)
                }
                if host.addresses.isEmpty { Hint("請連接有線網路或 Wi-Fi，再按重新整理。") }
                if !host.peers.isEmpty {
                    Picker(WorkspaceUI.pairedDevices, selection: $host.selected) {
                        Text("選擇裝置").tag("")
                        ForEach(host.peers, id: \.self) { Text(app.deviceLabel($0)).tag($0) }
                    }
                    Toggle("本次也允許對方傳送畫面", isOn: $host.video)
                        .help("Mac 主控時顯示為這台 Mac 的延伸桌面，Windows 主控時顯示為分享畫面視窗")
                    HStack {
                        Button(WorkspaceUI.startSharing) { confirm = true }
                            .buttonStyle(WorkspaceButtonStyle(.primary))
                            .disabled(host.selected.isEmpty || host.address.isEmpty)
                            .confirmationDialog("允許所選裝置操作主螢幕？", isPresented: $confirm, titleVisibility: .visible) {
                                Button("取消", role: .cancel) {}
                                Button("僅允許本次") { host.begin(app, pair: false) }
                            } message: {
                                Text(
                                    (host.video ? "畫面與鍵鼠控制" : "僅鍵鼠控制，不接收畫面") + "，" + app.deviceLabel(host.selected)
                                        + "。允許後請勿開啟敏感資料。")
                            }
                    }
                }
                Hint(host.peers.isEmpty ? "首次使用請顯示配對碼，讓對方輸入本機位址與配對碼。" : "選擇裝置並開始共享，對方必須在兩分鐘內連入。")
            } else {
                Text("本機位址  " + host.address).textSelection(.enabled)
                PairingCodeView(host: host)
                Hint("停止共享會結束本次連線並釋放鍵鼠。")
            }
            if !host.message.isEmpty { Text(host.message) }
            Hint(
                host.video
                    ? "本次可接收對方畫面與鍵鼠控制。按 Ctrl＋Option＋Escape 可緊急停止。" : "本次只接收鍵鼠控制。按 Ctrl＋Option＋Escape 可緊急停止。")
        }
    }
}

extension ReceiverState {
    /// The request shows "name（source IP）" so the user can check it; the saved device keeps
    /// only the name, because the address is found again on every connection.
    static func deviceName(_ shown: String) -> String {
        guard shown.hasSuffix("）"), let open = shown.range(of: "（", options: .backwards) else { return shown }
        let name = shown[..<open.lowerBound].trimmingCharacters(in: .whitespaces)
        return name.isEmpty ? shown : name
    }
}

/// The code this Mac shows and the approval of the computer that entered it.
struct PairingCodeView: View {
    @ObservedObject var host: ReceiverState
    var body: some View {
        if !host.code.isEmpty && host.request.isEmpty {
            HStack(spacing: 12) {
                Text(PairingCode.grouped(host.code)).font(.system(.largeTitle, design: .monospaced))
                    .accessibilityLabel("配對碼 " + host.code.map(String.init).joined(separator: " "))
                Button {
                    NSPasteboard.general.clearContents()
                    NSPasteboard.general.setString(host.code, forType: .string)
                } label: {
                    Image(systemName: "doc.on.doc")
                }.buttonStyle(.borderless).help("複製配對碼").accessibilityLabel("複製配對碼")
            }
            if let shown = host.codeShownAt {
                TimelineView(.periodic(from: shown, by: 1)) { context in
                    let left = PairingCode.secondsLeft(shownAt: shown, now: context.date)
                    ProgressView(value: Double(left), total: PairingCode.lifetime)
                        .frame(maxWidth: 220)
                        .accessibilityLabel("配對碼剩餘 \(left) 秒")
                }
            }
        }
        if !host.request.isEmpty {
            Text("「\(host.name)」要求配對").font(.headline)
            Hint(WorkspaceUI.receiverApproveHint)
            HStack {
                Button(WorkspaceUI.allowDevice) { host.decide(true) }.buttonStyle(WorkspaceButtonStyle(.primary))
                Button(WorkspaceUI.denyDevice) { host.decide(false) }
            }
        }
    }
}

/// Standby on the home page: whether paired computers can connect in, and the request of one
/// that is waiting for an answer.
struct StandbyBanner: View {
    @ObservedObject var app: AppState
    @ObservedObject var host: ReceiverState
    var body: some View {
        if !host.standbyRequest.isEmpty {
            DashboardCard {
                Label("「\(requester)」要求控制", systemImage: "person.badge.key").font(.headline)
                Hint("允許後，對方在 1 分鐘內重新連線即可控制這台 Mac。")
                HStack {
                    Button(WorkspaceUI.allowDevice) { host.answer(true) }.buttonStyle(WorkspaceButtonStyle(.primary))
                    Button(WorkspaceUI.denyDevice) { host.answer(false) }
                }
            }
        } else if host.standby && host.phase == "waiting" {
            Hint(app.standbyMode == .auto ? "待機中，已配對的電腦可直接連入" : "待機中，連入前會先詢問")
        } else if app.standbyMode != .off && host.phase == "idle" && app.connectionState == .disconnected
            && !host.peers.isEmpty
        {
            // A person stopped standby (or it could not start): it comes back only from here.
            HStack {
                Hint(host.message.isEmpty ? "待機已停止" : host.message)
                Button(WorkspaceUI.resumeStandby) { app.resumeStandby() }
            }
        }
    }
    private var requester: String {
        let id = host.standbyRequest.lowercased()
        let name = id == app.expectedFingerprint ? app.peerDisplayName : app.deviceProfiles[id]?.name ?? ""
        return name.isEmpty ? "裝置 " + String(id.prefix(8)) : name
    }
}

/// How the six-digit code is shown: "481 207", valid for two minutes.
enum PairingCode {
    static let lifetime: Double = 120
    static func grouped(_ code: String) -> String {
        code.count == 6 ? String(code.prefix(3)) + " " + String(code.suffix(3)) : code
    }
    static func secondsLeft(shownAt: Date, now: Date) -> Int {
        max(0, Int((lifetime - now.timeIntervalSince(shownAt)).rounded(.up)))
    }
}

extension AppState {
    /// A paired device's saved name, otherwise the start of its fingerprint.
    func deviceLabel(_ fingerprint: String) -> String {
        if let name = deviceProfiles[fingerprint]?.name, !name.isEmpty { return name }
        return "裝置 " + String(fingerprint.prefix(8))
    }
}
