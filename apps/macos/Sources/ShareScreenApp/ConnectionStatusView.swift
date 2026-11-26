import SwiftUI

struct ConnectionStatusView: View {
    @ObservedObject var app: AppState
    @State private var timer: Timer?
    @ViewBuilder private func adapters(_ inventory: NetworkInventory, endpoint: String?) -> some View {
        if let error = inventory.error { Text(error).foregroundStyle(.secondary) }
        if inventory.adapters.isEmpty { Text("尚無介面資訊").foregroundStyle(.secondary) }
        ForEach(inventory.adapters) { adapter in
            VStack(alignment: .leading, spacing: 4) {
                HStack {
                    Text(adapter.name).fontWeight(.medium)
                    if inventory.adapter(endpoint: endpoint)?.id == adapter.id { Text("目前使用").foregroundStyle(.green) }
                    Spacer()
                    Text("\(adapter.typeLabel) · \(adapter.up ? "已啟用":"未啟用")").foregroundStyle(.secondary)
                }
                Text(adapter.addresses.isEmpty ? "尚無 IP 位址" : adapter.addresses.joined(separator: "、")).font(.caption)
                    .textSelection(.enabled)
                if let speed = adapter.link_speed_bps {
                    Text("系統協商速度：\(Double(speed)/1_000_000,specifier:"%.0f") Mbps").font(.caption).foregroundStyle(
                        .secondary)
                }
            }.padding(.vertical, 3)
        }
    }
    var body: some View {
        Form {
            Section("診斷摘要") { DiagnosticCopyView(app: app) }
            Section("目前連線") {
                Text(
                    app.connectionState == "connected"
                        ? "已配對並建立加密連線" : (WorkspaceIssue.explain(app.connectionMessage)?.title ?? app.connectionMessage)
                )
                Text(app.peerVersionMessage)
                DisclosureGroup("原始狀態與錯誤代碼") {
                    Text(app.connectionMessage).textSelection(.enabled)
                    Text(app.videoMessage).textSelection(.enabled)
                }
                if let snapshot = app.networkSnapshot, app.connectionState == "connected" {
                    Text("Mac \(snapshot.local_endpoint ?? "未知") → Windows \(snapshot.peer_endpoint ?? "未知")")
                        .textSelection(.enabled)
                    if let rtt = snapshot.rtt_ms {
                        Text("往返延遲：\(rtt,specifier:"%.1f") ms")
                    } else {
                        Text(snapshot.supported ? "延遲：等待量測／樣本已過期" : "此 Agent 版本不支援連線診斷").foregroundStyle(.secondary)
                    }
                    if let rate = snapshot.video_mbps { Text("近期送出影像：\(rate,specifier:"%.1f") Mbps") }
                    Text("延遲是加密訊息的往返時間；影像速率不是線材最高速度。").font(.caption).foregroundStyle(.secondary)
                }
                Toggle("自動選擇已配對連線（有線優先，Wi-Fi 備援）", isOn: $app.automaticConnection)
                    .onChange(of: app.automaticConnection) { enabled in
                        if !enabled {
                            app.cancelAutomaticRouting()
                        } else {
                            app.saveConnectionSettings()
                            app.findWindows()
                        }
                    }
                Text(app.linkMessage).font(.callout)
                Text("切換會先停止鍵鼠與串流。重新連線後，需手動啟用控制或 Mac 延伸模式。").font(.caption).foregroundStyle(.secondary)
            }
            Section("Mac 延伸畫面") {
                if app.videoPhase == "active" {
                    Text(app.virtualDisplayPlacementMessage)
                    Text(app.cursorOverlayMessage)
                    Text(
                        "Mac 擷取：\(app.streamPerformance.capturedFPS,specifier:"%.1f") fps · 送出：\(app.streamPerformance.sentFPS,specifier:"%.1f") fps"
                    )
                    Text(
                        "編碼平均耗時：\(app.streamPerformance.averageEncodeMS,specifier:"%.1f") ms · 捨棄過期／忙碌影格：\(app.streamPerformance.droppedFPS,specifier:"%.1f") fps"
                    )
                    if let receiver = app.networkSnapshot?.receiver, receiver.stream_id == app.activeStreamID {
                        Text(
                            "Windows 收到：\(Double(receiver.received_fps_milli)/1000,specifier:"%.1f") fps · 顯示：\(Double(receiver.painted_fps_milli)/1000,specifier:"%.1f") fps"
                        )
                        Text(
                            "接收畫布：\(receiver.width)×\(receiver.height) · 解碼：\(Double(receiver.decode_us)/1000,specifier:"%.1f") ms · 色彩轉換：\(Double(receiver.convert_us)/1000,specifier:"%.1f") ms · 顯示：\(Double(receiver.paint_us)/1000,specifier:"%.1f") ms"
                        )
                        if let received = receiver.cursor_received_hz_milli,
                            let painted = receiver.cursor_painted_hz_milli,
                            let wait = receiver.cursor_latency_us, let longest = receiver.cursor_latency_max_us,
                            received > 0
                        {
                            Text(
                                "游標：Windows 每秒收到 \(Double(received)/1000,specifier:"%.0f") 次 · 重畫 \(Double(painted)/1000,specifier:"%.0f") 次 · 收到至重畫平均 \(Double(wait)/1000,specifier:"%.1f") ms · 最長 \(Double(longest)/1000,specifier:"%.1f") ms"
                            )
                        }
                    } else {
                        Text("Windows 處理量測：等待近期樣本／接收端未提供").foregroundStyle(.secondary)
                    }
                    Text("靜止畫面可能不持續更新；請在捲動時比較。送出影格不代表 Windows 已顯示。").font(.caption).foregroundStyle(.secondary)
                } else {
                    Text("啟用 Mac 延伸模式後，這裡會顯示游標繪製方式、延伸畫面位置與影像處理量測。").foregroundStyle(.secondary)
                }
            }
            if app.controlling || app.pointerRoutingStats.moves > 0 {
                Section("游標跨邊界檢查") {
                    Text(
                        "Mac 移動處理：平均 \(app.pointerRoutingStats.moveMeanMS,specifier:"%.2f") ms · 最長 \(Double(app.pointerRoutingStats.moveMaxUS)/1000,specifier:"%.2f") ms"
                    )
                    Text(
                        "事件等待處理：最長 \(Double(app.pointerRoutingStats.waitMaxUS)/1000,specifier:"%.0f") ms · 超過 20 ms：\(app.pointerRoutingStats.waitsOver20MS) 次 · 超過 50 ms：\(app.pointerRoutingStats.waitsOver50MS) 次"
                    )
                    if let input = app.networkSnapshot?.input, app.connectionState == "connected" {
                        Text(
                            "Windows 移動處理：平均 \(Double(input.mean_us)/1000,specifier:"%.2f") ms · 最長 \(Double(input.max_us)/1000,specifier:"%.2f") ms（\(input.samples) 次）"
                        )
                        Text("包含驗證、螢幕檢查與輸入注入；不包含網路排隊與螢幕更新。停止移動後樣本會過期。").font(.caption).foregroundStyle(.secondary)
                    }
                    Text("移動事件：\(app.pointerRoutingStats.moves) · 到達邊界：\(app.pointerRoutingStats.edges)")
                    Text(
                        "來源未辨認：\(app.pointerRoutingStats.missingSource) · Windows 接管：\(app.pointerRoutingStats.windowsEntries) · 返回 Mac：\(app.pointerRoutingStats.macReturns) · Mac 拖曳：\(app.pointerRoutingStats.macDrags)"
                    )
                    Text("桌面切換／輸入擷取復原：\(app.pointerRoutingStats.tapRecoveries) 次")
                    Text("螢幕交接後略過舊移動事件：\(app.pointerRoutingStats.staleMoves) 次")
                    Text("以上僅計算事件次數；每次啟動控制重新計算。").font(.caption).foregroundStyle(.secondary)
                }
            }
            Section("游標軌跡錄製（除錯用）") {
                HStack {
                    if app.pointerTraceActive {
                        Button("停止並儲存") { app.stopPointerTrace() }
                    } else {
                        Button("錄製 60 秒") { app.startPointerTrace() }.disabled(!app.controlling)
                    }
                    if let file = app.pointerTraceFile, !app.pointerTraceActive {
                        Button("在 Finder 顯示") { NSWorkspace.shared.activateFileViewerSelecting([file]) }
                    }
                }
                if !app.pointerTraceMessage.isEmpty { Text(app.pointerTraceMessage).font(.callout) }
                Text("預設關閉，每次需手動開始，60 秒或 10,000 筆後自動停止。只記錄游標位置、螢幕排列與路由決策；不記錄按鍵、文字或畫面。檔案只存在這台 Mac，不會傳送。").font(.caption)
                    .foregroundStyle(.secondary)
            }
            Section("Mac 網路介面") {
                adapters(
                    app.localNetwork,
                    endpoint: app.connectionState == "connected" ? app.networkSnapshot?.local_endpoint : nil)
            }
            Section("Windows 網路介面") {
                if let remote = app.networkSnapshot?.remote, app.connectionState == "connected" {
                    adapters(remote, endpoint: app.networkSnapshot?.peer_endpoint)
                    if let age = app.networkSnapshot?.report_age_ms, age > 15_000 {
                        Text("資訊已過期，等待 Windows 更新").foregroundStyle(.orange)
                    }
                    ForEach(app.linkCandidates) { candidate in
                        HStack {
                            Text("\(candidate.adapter.typeLabel)：\(candidate.address)").textSelection(.enabled)
                            Spacer()
                            if candidate.address == app.networkSnapshot?.peer_endpoint {
                                Text("已連線")
                            } else {
                                Button("檢查並切換") { app.checkLink(candidate) }.disabled(app.checkingLink)
                            }
                        }
                    }
                    if app.linkCandidates.count < 2 {
                        Text("要使用備援連線，Windows Agent 必須同時監聽 Wi-Fi 與有線 IP；只有一個位址時無法切換。").font(.caption).foregroundStyle(
                            .secondary)
                    }
                } else {
                    Text(
                        app.connectionState == "connected"
                            ? "目前 Agent 未提供介面資訊，請更新 Windows 開發版。" : "完成配對並連線後顯示，尚未連線時不掃描區網。"
                    ).foregroundStyle(.secondary)
                }
            }
            Section("線材與連接埠偵測") { HardwarePanel(app: app) }
            Section("螢幕與連接埠") {
                if app.remoteMonitors.isEmpty { Text("連線後顯示 Windows 螢幕與連接資訊").foregroundStyle(.secondary) }
                ForEach(app.remoteMonitors) { monitor in
                    Text(
                        "\(app.monitorName(monitor)) · \(monitor.connector ?? "連接類型未確認") · \(monitor.width)×\(monitor.height)"
                    )
                }
                Text("顯示系統回報的訊號類型。線材品牌、額定規格與機身插孔位置目前無法確認；USB-C 外形不代表 Thunderbolt 網路已可用。").font(.caption)
                    .foregroundStyle(.secondary)
            }
            Button("重新偵測本機介面") { app.refreshNetwork() }
        }.formStyle(.grouped).padding(16).frame(minWidth: 740, minHeight: 600)
            .onAppear {
                app.refreshNetwork()
                app.refreshHardware()
                timer?.invalidate()
                timer = Timer.scheduledTimer(withTimeInterval: 2, repeats: true) { [weak state = app] _ in
                    state?.refreshNetwork()
                }
            }
            .onDisappear {
                timer?.invalidate()
                timer = nil
            }
    }
}
