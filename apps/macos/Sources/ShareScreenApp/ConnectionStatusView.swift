import SwiftUI

struct ConnectionStatusView: View {
    /// Shown while the session runs over Wi-Fi on either computer.
    static let wirelessAdvice =
        "目前經由 Wi-Fi 連線。畫面或游標不順時，可改用線材直連；Mac 關閉 AirDrop 可減少 Wi-Fi 延遲突波，Windows 可在 Wi-Fi 介面卡的電源管理關閉省電。"
    @ObservedObject var app: AppState
    @State var section = 0
    @State private var refreshID: UInt = 0
    @State private var panel = DiagnosticsWindow.Reference()
    @ViewBuilder private func adapters(_ inventory: NetworkInventory, endpoint: String?) -> some View {
        if let error = inventory.error { Text(error).foregroundStyle(.secondary) }
        if inventory.adapters.isEmpty { Text("尚無介面資訊").foregroundStyle(.secondary) }
        ForEach(inventory.adapters) { adapter in
            VStack(alignment: .leading, spacing: 4) {
                HStack {
                    Text(adapter.name).fontWeight(.medium)
                    if inventory.adapter(endpoint: endpoint)?.id == adapter.id { Text("目前使用").foregroundStyle(.green) }
                    Spacer()
                    Text("\(adapter.typeLabel)，\(adapter.up ? "已啟用":"未啟用")").foregroundStyle(.secondary)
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
        let _ = refreshID
        VStack(spacing: 0) {
            DiagnosticTabs(section: $section).padding(.horizontal, 20).padding(.top, 16)
            Form {
                if section == 0 {
                    Section("目前連線") {
                        Text(
                            app.connectionState == "connected"
                                ? "已配對並建立加密連線"
                                : (WorkspaceIssue.explain(app.connectionMessage)?.title ?? app.connectionMessage)
                        )
                        Text(app.peerVersionMessage)
                        if let roles = app.sessionRoles { Text(roles.summary) }
                        FormDisclosure(title: "原始狀態與錯誤代碼") {
                            Text(app.connectionMessage).textSelection(.enabled)
                            Text(app.videoMessage).textSelection(.enabled)
                        }
                        if let snapshot = app.networkSnapshot, app.connectionState == "connected" {
                            Text(
                                "本機 \(snapshot.local_endpoint ?? "未知")，\(app.peerName) \(snapshot.peer_endpoint ?? "未知")"
                            )
                            .textSelection(.enabled)
                            if let rtt = snapshot.rtt_ms {
                                Text("往返延遲：\(rtt,specifier:"%.1f") ms")
                            } else {
                                Text(snapshot.supported ? "延遲：等待量測／樣本已過期" : "此 Agent 版本不支援連線診斷").foregroundStyle(
                                    .secondary)
                            }
                            if let fps = snapshot.video_written_fps { Text("完成連線寫入：\(fps,specifier:"%.1f") fps") }
                            if let rate = snapshot.video_mbps { Text("近期送出影像：\(rate,specifier:"%.1f") Mbps") }
                            if let write = snapshot.video_write_ms {
                                Text("影像寫入連線：每幀 \(write,specifier:"%.1f") ms")
                            }
                            if let queue = snapshot.video_queue_ms {
                                Text("影像排隊延遲：\(queue,specifier:"%.1f") ms")
                            }
                            if app.wirelessRoute {
                                Text(Self.wirelessAdvice).font(.caption).foregroundStyle(.secondary)
                            }
                            Text("延遲是加密訊息的往返時間；影像速率不是線材最高速度。").font(.caption).foregroundStyle(.secondary)
                        }
                        // One switch for this, on the settings page; here only its state.
                        Text("自動尋找已配對裝置：\(app.automaticConnection ? "已開啟" : "已關閉")。可在「\(WorkspaceUI.settings)」頁變更。")
                        Text(app.linkMessage).font(.callout)
                        Text("切換會先停止鍵鼠與串流。重新連線後，需手動開始控制或\(WorkspaceUI.macMode)。").font(.caption).foregroundStyle(
                            .secondary)
                    }
                    Section(WorkspaceUI.macMode) {
                        if app.videoPhase == "active" {
                            if let failure = app.lastCodecFailure {
                                Text("上次啟動未成功：" + failure).foregroundStyle(.secondary)
                            }
                            if let elapsed = app.startupElapsedMS {
                                Text("延伸就緒：\(elapsed) ms，\(app.startupRetried ? "重試後成功" : "首次成功")")
                            }
                            Text(app.virtualDisplayPlacementMessage)
                            Text(app.cursorOverlayMessage)
                            Text(
                                "\(app.displayStream.profile.label)，目標 \(app.displayStream.targetRate/1_000_000) Mbps"
                            )
                            Text(
                                "Mac 擷取：\(app.streamPerformance.capturedFPS,specifier:"%.1f") fps，編碼入列：\(app.streamPerformance.sentFPS,specifier:"%.1f") fps"
                            )
                            Text(
                                "編碼平均耗時：\(app.streamPerformance.averageEncodeMS,specifier:"%.1f") ms，捨棄過期／忙碌影格：\(app.streamPerformance.droppedFPS,specifier:"%.1f") fps"
                            )
                            if let receiver = app.networkSnapshot?.receiver, receiver.stream_id == app.activeStreamID {
                                if let gpu = receiver.gpu_presenting {
                                    Text(gpu ? "Windows 使用 D3D11 影像路徑" : "Windows 使用 CPU 解碼與相容顯示")
                                }
                                let output = receiver.gpu_presenting == true ? "提交呈現" : "顯示"
                                Text(
                                    "Windows 收到：\(Double(receiver.received_fps_milli)/1000,specifier:"%.1f") fps，\(output)：\(Double(receiver.painted_fps_milli)/1000,specifier:"%.1f") fps"
                                )
                                if receiver.gpu_presenting == true {
                                    Text(
                                        "接收畫布：\(receiver.width)×\(receiver.height)，解碼呼叫：\(Double(receiver.decode_us)/1000,specifier:"%.1f") ms，GPU 提交：\(Double(receiver.paint_us)/1000,specifier:"%.1f") ms"
                                    )
                                } else {
                                    Text(
                                        "接收畫布：\(receiver.width)×\(receiver.height)，解碼：\(Double(receiver.decode_us)/1000,specifier:"%.1f") ms，色彩轉換：\(Double(receiver.convert_us)/1000,specifier:"%.1f") ms，顯示：\(Double(receiver.paint_us)/1000,specifier:"%.1f") ms"
                                    )
                                }
                                if let received = receiver.cursor_received_hz_milli,
                                    let painted = receiver.cursor_painted_hz_milli,
                                    let wait = receiver.cursor_latency_us, let longest = receiver.cursor_latency_max_us,
                                    received > 0
                                {
                                    Text(
                                        "游標：Windows 每秒收到 \(Double(received)/1000,specifier:"%.0f") 次，重畫 \(Double(painted)/1000,specifier:"%.0f") 次，收到至重畫平均 \(Double(wait)/1000,specifier:"%.1f") ms，最長 \(Double(longest)/1000,specifier:"%.1f") ms"
                                    )
                                }
                            } else {
                                Text("Windows 處理量測：等待近期樣本／接收端未提供").foregroundStyle(.secondary)
                            }
                            Text("靜止畫面可能不持續更新；請在捲動時比較。送出影格不代表 Windows 已顯示。").font(.caption).foregroundStyle(.secondary)
                        } else {
                            Text("啟用延伸桌面後，這裡會顯示游標繪製方式、延伸畫面位置與影像處理量測。").foregroundStyle(.secondary)
                        }
                    }
                }
                if section == 2 {
                    Section("診斷摘要") { DiagnosticCopyView(app: app) }
                    if app.controlling || app.pointerRoutingStats.moves > 0 {
                        Section("游標跨邊界檢查") {
                            Text(
                                "Mac 移動處理：平均 \(app.pointerRoutingStats.moveMeanMS,specifier:"%.2f") ms，最長 \(Double(app.pointerRoutingStats.moveMaxUS)/1000,specifier:"%.2f") ms"
                            )
                            Text(app.pointerRoutingStats.waitSummary)
                            Text(
                                "超過 20 ms：\(app.pointerRoutingStats.waitsOver20MS) 次，超過 50 ms：\(app.pointerRoutingStats.waitsOver50MS) 次"
                            )
                            if app.pointerRoutingStats.entrySamples > 0 {
                                let stats = app.pointerRoutingStats
                                Text(
                                    "進入 Windows：平均 \(stats.entryMeanMS,specifier:"%.1f") ms，最長 \(Double(stats.entryMaxUS)/1000,specifier:"%.1f") ms（接管至首筆移動入列）"
                                )
                                Text(
                                    "各階段最長：事件等待 \(Double(stats.entryWaitMaxUS)/1000,specifier:"%.1f") ms，接管 \(Double(stats.entryCaptureMaxUS)/1000,specifier:"%.1f") ms，入列 \(Double(stats.entrySendMaxUS)/1000,specifier:"%.1f") ms"
                                )
                            }
                            if app.pointerRoutingStats.returnSamples > 0 {
                                Text(
                                    "Windows → Mac 交接：平均 \(app.pointerRoutingStats.returnMeanMS,specifier:"%.1f") ms，最長 \(Double(app.pointerRoutingStats.returnMaxUS)/1000,specifier:"%.1f") ms"
                                )
                            }
                            if let input = app.networkSnapshot?.input, app.connectionState == "connected" {
                                Text(
                                    "Windows 移動處理：平均 \(Double(input.mean_us)/1000,specifier:"%.2f") ms，最長 \(Double(input.max_us)/1000,specifier:"%.2f") ms（\(input.samples) 次）"
                                )
                                Text("包含驗證、螢幕檢查與輸入注入；不包含網路排隊與螢幕更新。停止移動後樣本會過期。").font(.caption).foregroundStyle(
                                    .secondary)
                            }
                            Text("移動事件：\(app.pointerRoutingStats.moves)，到達邊界：\(app.pointerRoutingStats.edges)")
                            Text(
                                "來源未辨認：\(app.pointerRoutingStats.missingSource)，Windows 接管：\(app.pointerRoutingStats.windowsEntries)，返回 Mac：\(app.pointerRoutingStats.macReturns)，Mac 拖曳：\(app.pointerRoutingStats.macDrags)，邊緣擋下：\(app.pointerRoutingStats.heldCrossings)"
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
                        Text("預設關閉，每次需手動開始，60 秒或 10,000 筆後自動停止。只記錄游標位置、螢幕排列與路由決策；不記錄按鍵、文字或畫面。檔案只存在這台 Mac，不會傳送。").font(
                            .caption
                        )
                        .foregroundStyle(.secondary)
                    }
                }
                if section == 1 {
                    Section("Mac 網路介面") {
                        adapters(
                            app.localNetwork,
                            endpoint: app.connectionState == "connected" ? app.networkSnapshot?.local_endpoint : nil)
                    }
                    Section("\(app.peerName)網路介面") {
                        if let remote = app.networkSnapshot?.remote, app.connectionState == "connected" {
                            adapters(remote, endpoint: app.networkSnapshot?.peer_endpoint)
                            if let age = app.networkSnapshot?.report_age_ms, age > 15_000 {
                                Text("資訊已過期，等待\(app.peerName)更新").foregroundStyle(.orange)
                            }
                            let groups = app.groupedLinkCandidates
                            ForEach(groups.likely) { candidate in candidateRow(candidate) }
                            if !groups.other.isEmpty {
                                FormDisclosure(title: "其他位址（這台 Mac 可能連不到）：\(groups.other.count) 個") {
                                    Text("通常是\(app.peerName)的虛擬網卡（例如 Hyper-V、VMware）或不同網段。自動重新連線會最後才嘗試它們。")
                                        .font(.caption).foregroundStyle(.secondary)
                                    ForEach(groups.other) { candidate in candidateRow(candidate) }
                                }
                            }
                            if groups.likely.count < 2 {
                                Text("要使用備援連線，\(app.peerName)必須同時監聽 Wi-Fi 與有線 IP；只有一個位址時無法切換。").font(.caption)
                                    .foregroundStyle(
                                        .secondary)
                            }
                        } else {
                            Text(
                                app.connectionState == "connected"
                                    ? "\(app.peerName)未提供介面資訊，請更新對方的 ShareScreen。" : "完成配對並連線後顯示，尚未連線時不掃描區網。"
                            ).foregroundStyle(.secondary)
                        }
                    }
                    Section("線材與連接埠偵測") { HardwarePanel(app: app) }
                    Section("螢幕與連接埠") {
                        if app.remoteMonitors.isEmpty { Text("連線後顯示對方螢幕與連接資訊").foregroundStyle(.secondary) }
                        ForEach(app.remoteMonitors) { monitor in
                            Text(
                                "\(app.monitorName(monitor))，\(monitor.connector ?? "連接類型未確認")，\(monitor.width)×\(monitor.height)"
                            )
                        }
                        Text("顯示系統回報的訊號類型。線材品牌、額定規格與機身插孔位置目前無法確認；USB-C 外形不代表 Thunderbolt 網路已可用。").font(.caption)
                            .foregroundStyle(.secondary)
                    }
                    Button("重新偵測本機介面") { app.refreshNetwork() }
                }
            }.formStyle(.grouped)
        }.frame(minWidth: 640, minHeight: 520)
            .background(DiagnosticsWindow(reference: panel))
            .onReceive(app.telemetry) { _ in
                if let window = panel.window, window.isVisible && !window.isMiniaturized && window.alphaValue != 0 {
                    refreshID &+= 1
                }
            }
            .onAppear {
                app.refreshNetwork()
                app.refreshHardware()
            }
    }
    private func candidateRow(_ candidate: LinkCandidate) -> some View {
        HStack {
            Text("\(candidate.adapter.typeLabel)：\(candidate.address)").textSelection(.enabled)
            Spacer()
            if candidate.address == app.networkSnapshot?.peer_endpoint {
                Text(WorkspaceUI.phaseConnected)
            } else {
                Button("檢查並切換") { app.checkLink(candidate) }.disabled(app.checkingLink)
            }
        }
    }
}

private struct DiagnosticsWindow: NSViewRepresentable {
    final class Reference { weak var window: NSWindow? }
    final class Probe: NSView {
        var reference: Reference?
        override func viewDidMoveToWindow() {
            super.viewDidMoveToWindow()
            reference?.window = window
        }
    }
    let reference: Reference
    func makeNSView(context: Context) -> Probe {
        let view = Probe()
        view.reference = reference
        return view
    }
    func updateNSView(_ nsView: Probe, context: Context) {}
}

/// A disclosure row for a grouped Form. Inside such a Form, DisclosureGroup's triangle exposes no
/// accessibility action, so VoiceOver and automation could not open it. The title here is a
/// button that reports whether the content is shown.
struct FormDisclosure<Content: View>: View {
    let title: String
    @ViewBuilder let content: () -> Content
    @State private var expanded = false

    var body: some View {
        Button {
            expanded.toggle()
        } label: {
            HStack(spacing: 6) {
                Image(systemName: "chevron.right")
                    .rotationEffect(.degrees(expanded ? 90 : 0))
                    .foregroundStyle(.secondary)
                    .accessibilityHidden(true)
                Text(title)
                Spacer()
            }
            .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
        .accessibilityValue(expanded ? "已展開" : "已收合")
        if expanded {
            content().padding(.leading, 20)
        }
    }
}
