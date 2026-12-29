import AppKit
import SwiftUI

/// Explicit allowlist: no config dump, identity files, names, codes or event history.
enum DiagnosticSummary {
    private static func host(_ text: String) -> String? {
        let candidate = text.contains(":") ? "[\(text)]:1" : "\(text):1"
        return NetworkEndpoint(candidate).map { NetworkEndpoint.normalizedHost($0.host) }
    }
    private static func endpoint(_ text: String?) -> String {
        guard let text, let value = NetworkEndpoint(text) else { return "未確認" }
        let address = NetworkEndpoint.normalizedHost(value.host)
        return address.contains(":") ? "[\(address)]:\(value.port)" : "\(address):\(value.port)"
    }
    private static func issue(_ text: String) -> String {
        let text = text.lowercased()
        if ["權限", "授權", "permission", "denied"].contains(where: text.contains) { return "權限未就緒" }
        if ["逾時", "timeout", "timed out"].contains(where: text.contains) { return "連線逾時" }
        if ["身分", "憑證", "identity", "certificate", "fingerprint", "tls"].contains(where: text.contains) {
            return "配對／加密驗證問題"
        }
        if ["解析度", "螢幕", "排列", "geometry", "monitor"].contains(where: text.contains) { return "螢幕排列或尺寸需要確認" }
        if ["鍵碼", "按鍵", "keycode"].contains(where: text.contains) { return "有不支援的按鍵" }
        if ["斷線", "傳送", "disconnect", "connection"].contains(where: text.contains) { return "連線中斷或傳送失敗" }
        return "其他錯誤（詳情請查看程式畫面）"
    }
    static func render(
        _ app: AppState,
        version: String = Bundle.main.object(forInfoDictionaryKey: "CFBundleVersion") as? String ?? "開發版",
        os: OperatingSystemVersion = ProcessInfo.processInfo.operatingSystemVersion
    ) -> String {
        let version =
            version.count <= 40
                && version.allSatisfy({ $0.isASCII && ($0.isLetter || $0.isNumber || ".+-".contains($0)) })
            ? version : "開發版"
        let connected = app.connectionState == .connected
        let connection: String
        switch app.connectionState {
        case .connected: connection = "已建立加密連線"
        case .connecting: connection = WorkspaceUI.phaseConnecting
        case .reconnecting: connection = "重新連線中"
        case .disconnected: connection = "尚未連線"
        case .error: connection = "連線失敗"
        }
        let mode: String
        switch app.videoPhase {
        case .off: mode = WorkspaceUI.windowsMode
        case .active: mode = WorkspaceUI.macMode
        case .error: mode = "延伸失敗，已恢復\(WorkspaceUI.windowsMode)"
        case .preparing, .ready, .presented, .stopping: mode = "顯示模式切換中"
        }
        var lines = [
            "ShareScreen 診斷摘要", "版本：\(version)", "建置：\(BuildLabel.text(BuildLabel.current) ?? "未記錄")",
            "macOS：\(os.majorVersion).\(os.minorVersion).\(os.patchVersion)",
            "配對：\(app.expectedFingerprint.isEmpty ? WorkspaceUI.phaseUnpaired : "已記住 Windows")", "連線：\(connection)",
            "鍵鼠控制：\(app.controlling ? "開啟" : "停止")", "目前輸入：\(app.remoteOwnership ? "Windows" : "Mac")",
            "鍵鼠權限：\(app.accessibilityGranted ? "已允許" : "未允許")", "畫面擷取權限：\(app.screenCaptureGranted ? "已允許" : "未允許")",
            "顯示模式：\(mode)", "排列：\(app.demoMode ? "示範預覽" : app.arrangementReady ? "已套用且符合目前螢幕" : "需要確認")",
            "自動選擇連線：\(app.automaticConnection ? "開啟" : "關閉")",
        ]
        let macScreens = app.diagnosticMacScreens
        if macScreens.isEmpty { lines.append("Mac 螢幕：目前未取得原生資訊") }
        for (index, block) in macScreens.prefix(8).enumerated() {
            lines.append("Mac 螢幕 \(index+1)：\(block.width)×\(block.height)（邏輯尺寸）")
        }
        if connected {
            lines.append("對方螢幕數：\(app.remoteMonitors.count)")
            for (index, monitor) in app.remoteMonitors.prefix(7).enumerated() {
                let size =
                    (1...32768).contains(monitor.width) && (1...32768).contains(monitor.height)
                    ? "\(monitor.width)×\(monitor.height)" : "尺寸未確認"
                let scale = (50...400).contains(monitor.scale) ? "\(monitor.scale)%" : "未確認"
                lines.append("對方螢幕 \(index+1)：\(size)，縮放 \(scale)")
            }
        } else {
            lines.append("對方螢幕：尚未連線，未確認")
        }
        func adapters(_ title: String, _ report: NetworkInventory) {
            for (index, adapter) in report.adapters.prefix(24).enumerated() {
                let addresses = adapter.addresses.prefix(8).compactMap(host).joined(separator: "、")
                lines.append(
                    "\(title)介面 \(index+1)：\(adapter.typeLabel)，\(adapter.up ? "已啟用" : "未啟用")，IP \(addresses.isEmpty ? "未確認" : addresses)"
                )
            }
        }
        adapters("Mac ", app.localNetwork)
        if connected, let snapshot = app.networkSnapshot {
            lines.append("實際端點：\(endpoint(snapshot.local_endpoint)) → \(endpoint(snapshot.peer_endpoint))")
            if let age = snapshot.rtt_age_ms, age <= 15_000, let rtt = snapshot.rtt_ms, rtt.isFinite, rtt >= 0 {
                lines.append(String(format: "近期訊息往返：%.1f ms", rtt))
            } else {
                lines.append("訊息往返：未取得近期樣本")
            }
            if let age = snapshot.report_age_ms, age <= 15_000, let report = snapshot.remote {
                adapters("Windows ", report)
            } else {
                lines.append("Windows 網路介面：未取得近期資料")
            }
        }
        if app.videoPhase == .active {
            if let elapsed = app.startupElapsedMS {
                lines.append("延伸就緒：\(elapsed) ms，\(app.startupRetried ? "重試後成功" : "首次成功")")
            }
            if let fps = app.networkSnapshot?.video_written_fps {
                lines.append(String(format: "完成連線寫入：%.1f fps", fps))
            }
            if let write = app.networkSnapshot?.video_write_ms {
                lines.append(String(format: "每幀寫入：%.1f ms", write))
            }
            if app.videoPhase == .active {
                lines.append("接收端要求的關鍵幀：\(app.displayStream.refreshRequests) 次")
            }
            if let queue = app.networkSnapshot?.video_queue_ms {
                lines.append(String(format: "影像排隊延遲：%.1f ms", queue))
            }
            let perf = app.streamPerformance
            lines.append(
                String(
                    format: "Mac 擷取／編碼入列：%.1f／%.1f fps，編碼 %.1f ms，捨棄 %.1f fps", perf.capturedFPS, perf.sentFPS,
                    perf.averageEncodeMS, perf.droppedFPS))
            if let receiver = app.networkSnapshot?.receiver, receiver.stream_id == app.activeStreamID {
                lines.append(
                    String(
                        format: "Windows 收到／顯示：%.1f／%.1f fps，解碼／轉換／顯示 %.1f／%.1f／%.1f ms",
                        Double(receiver.received_fps_milli) / 1000, Double(receiver.painted_fps_milli) / 1000,
                        Double(receiver.decode_us) / 1000, Double(receiver.convert_us) / 1000,
                        Double(receiver.paint_us) / 1000))
                lines.append("接收畫布：\(receiver.width)×\(receiver.height)")
            }
            let receiver = app.networkSnapshot?.receiver.flatMap { $0.stream_id == app.activeStreamID ? $0 : nil }
            lines.append(
                VideoPipeline(
                    mac: perf, writtenFPS: app.networkSnapshot?.video_written_fps, receiver: receiver,
                    targetFPS: app.streamProfile.normalized.fps
                ).summary)
        }
        if app.controlling || app.pointerRoutingStats.moves > 0 {
            let route = app.pointerRoutingStats
            lines.append(
                String(format: "Mac 移動處理：平均 %.2f ms，最長 %.2f ms", route.moveMeanMS, Double(route.moveMaxUS) / 1000))
            lines.append(route.waitSummary)
            if route.entrySamples > 0 {
                lines.append(
                    String(
                        format: "進入 Windows：事件等待最長 %.1f ms，接管最長 %.1f ms，首筆入列最長 %.1f ms",
                        Double(route.entryWaitMaxUS) / 1000, Double(route.entryCaptureMaxUS) / 1000,
                        Double(route.entrySendMaxUS) / 1000))
            }
            if connected, let input = app.networkSnapshot?.input {
                lines.append(
                    String(
                        format: "Windows 移動處理：平均 %.2f ms，最長 %.2f ms，%u 次", Double(input.mean_us) / 1000,
                        Double(input.max_us) / 1000, input.samples))
            }
            lines.append(
                "游標路由次數：移動 \(route.moves)，邊界 \(route.edges)，來源未辨認 \(route.missingSource)，Windows 接管 \(route.windowsEntries)，返回 Mac \(route.macReturns)，Mac 拖曳 \(route.macDrags)，邊緣擋下 \(route.heldCrossings)"
            )
            lines.append("輸入擷取復原次數：\(route.tapRecoveries)")
            lines.append("螢幕交接後略過舊移動：\(route.staleMoves)")
        }
        var issues: [String] = []
        if app.connectionState == .error || app.connectionState == .reconnecting {
            issues.append(issue(app.connectionMessage))
        }
        if app.videoPhase == .error { issues.append(issue(app.videoMessage)) }
        if let error = app.inlineError { issues.append(issue(error)) }
        if !issues.isEmpty { lines.append("問題分類：\(Set(issues).sorted().joined(separator: "、"))") }
        lines.append("此摘要含 IP 與裝置狀態；不含配對碼、金鑰、憑證、裝置名稱或鍵盤內容。")
        return lines.joined(separator: "\n")
    }
}

struct DiagnosticCopyView: View {
    @ObservedObject var app: AppState
    @State private var copyResult = ""
    var alwaysVisible = false
    @State private var expanded = false
    @State private var summary = ""
    var body: some View {
        VStack(alignment: .leading, spacing: 8) {
            HStack {
                Button(WorkspaceUI.copyReport) {
                    app.refreshPermissions()
                    let generation = NSPasteboard.general.changeCount
                    copyResult = "正在更新診斷摘要…"
                    let result = $copyResult
                    app.refreshNetwork(completion: { [weak state = app] in
                        guard let app = state else { return }
                        guard NSPasteboard.general.changeCount == generation else {
                            result.wrappedValue = "剪貼簿已變更，請重新複製"
                            return
                        }
                        NSPasteboard.general.clearContents()
                        result.wrappedValue =
                            NSPasteboard.general.setString(DiagnosticSummary.render(app), forType: .string)
                            ? "已複製診斷摘要" : "複製失敗，請重試"
                    })
                }
                Text(copyResult).font(.caption).foregroundStyle(.secondary)
            }
            Text(WorkspaceUI.reportHint).font(.caption).foregroundStyle(.secondary)
            Group {
                if alwaysVisible {
                    Text(summary).font(.system(.caption, design: .monospaced)).textSelection(.enabled)
                        .fixedSize(horizontal: false, vertical: true)
                } else {
                    DisclosureGroup("查看摘要", isExpanded: $expanded) {
                        Text(summary).font(.system(.caption, design: .monospaced))
                            .textSelection(.enabled).fixedSize(horizontal: false, vertical: true)
                    }
                }
            }
            .onAppear {
                if alwaysVisible {
                    expanded = true
                    summary = DiagnosticSummary.render(app)
                }
            }
            .onChange(of: expanded) { open in summary = open ? DiagnosticSummary.render(app) : "" }
            .onReceive(app.telemetry) { _ in if expanded { summary = DiagnosticSummary.render(app) } }
            .onChange(of: app.connectionState) { _ in if expanded { summary = DiagnosticSummary.render(app) } }
        }
    }
}

/// The four numbers the diagnostics card shows at a glance; "—" when there is no recent sample.
enum DiagnosticKPI {
    struct Item: Equatable, Identifiable {
        let label: String
        let value: String
        var id: String { label }
    }
    static func items(
        connected: Bool, snapshot: NetworkSnapshot?, streamID: UInt64?, encodeMS: Double
    ) -> [Item] {
        let live = connected ? snapshot : nil
        func number(_ value: Double?, _ unit: String, digits: Int = 1) -> String {
            guard let value, value.isFinite else { return "—" }
            return String(format: "%.\(digits)f \(unit)", value)
        }
        let receiver = live?.receiver.flatMap { $0.stream_id == streamID && streamID != nil ? $0 : nil }
        return [
            Item(label: "往返延遲", value: number(live?.rtt_ms, "ms")),
            Item(label: "影像速率", value: number(streamID == nil ? nil : live?.video_mbps, "Mbps")),
            Item(
                label: "Windows 顯示",
                value: number(receiver.map { Double($0.painted_fps_milli) / 1000 }, "fps")),
            Item(label: "Mac 編碼", value: number(streamID == nil || encodeMS <= 0 ? nil : encodeMS, "ms")),
        ]
    }
}

/// Sampled with the rest of the telemetry; only these four labels redraw.
struct DiagnosticKPIRow: View {
    @ObservedObject var app: AppState
    var body: some View {
        let items = DiagnosticKPI.items(
            connected: app.connectionState == .connected, snapshot: app.networkSnapshot,
            streamID: app.activeStreamID, encodeMS: app.streamPerformance.averageEncodeMS)
        HStack(alignment: .top, spacing: 0) {
            ForEach(items) { item in
                VStack(alignment: .leading, spacing: 2) {
                    Text(item.label).font(.caption).foregroundStyle(.secondary)
                    Text(item.value).monospacedDigit()
                }
                .frame(maxWidth: .infinity, alignment: .leading)
                .accessibilityElement(children: .combine)
            }
        }
    }
}
