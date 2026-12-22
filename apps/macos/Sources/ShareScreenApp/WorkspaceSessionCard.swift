import SwiftUI

/// Shown once setup is complete: start or stop control and choose the mode.
struct SessionCard: View {
    @ObservedObject var app: AppState
    @State private var confirmDesk = false
    @State private var confirmReverse = false
    let performNextStep: () -> Void
    let openArrangement: () -> Void
    private var readiness: SetupReadiness { app.setupReadiness }
    private var macActive: Bool { app.videoPhase == "active" }
    private var idle: Bool { ["off", "error"].contains(app.videoPhase) }
    private var canStartMac: Bool {
        app.macModeTargetReady && app.accessibilityGranted && app.screenCaptureGranted && idle
    }

    var body: some View {
        DashboardCard {
            HStack {
                Text("鍵鼠控制").font(.headline)
                Spacer()
                Label(peerName, systemImage: "laptopcomputer").font(.callout).foregroundStyle(.secondary)
            }
            if let roles = app.sessionRoles { Hint(roles.summary) }
            Text(readiness.explanation).fixedSize(horizontal: false, vertical: true)
            HStack {
                Button(readiness.button, action: performNextStep)
                    .buttonStyle(.borderedProminent).tint(WorkspacePalette.accent).keyboardShortcut(.defaultAction)
                    .controlSize(.large)
                    .disabled(readiness.busy)
                if app.resumeAvailable && app.arrangementReady && !app.controlling {
                    Button(app.preferredMode == "mac" ? "繼續延伸桌面" : "繼續控制對方") { app.continueWorkspace() }
                        .disabled(
                            !app.accessibilityGranted || (app.preferredMode == "mac" && !app.screenCaptureGranted))
                }
                Spacer()
                if app.videoSupported && app.sessionRoles?.send_input == true && !app.controlling && idle
                    && !app.checkingLink
                    && app.expectedFingerprint.count == 64
                {
                    Button("讓對方控制本機") { confirmReverse = true }
                        .disabled(!app.accessibilityGranted)
                        .confirmationDialog(
                            "允許已配對裝置操作本機？", isPresented: $confirmReverse, titleVisibility: .visible
                        ) {
                            Button("僅允許本次") { app.allowWindowsControl() }
                            Button("取消", role: .cancel) {}
                        } message: {
                            Text("將中斷目前連線並交換鍵鼠方向。對方可操作本機主螢幕，請勿在控制期間開啟敏感資料。按 Ctrl＋Option＋Escape 結束。")
                        }
                }
                Button("中斷連線") { app.disconnect() }
            }
            if app.controlling && app.sessionRoles?.send_video == true, let peer = AppRelease(app.peerAppVersion),
                peer >= AppRelease("0.14.6")!
            {
                Toggle(
                    peer >= AppRelease("0.14.8")! ? "本次允許對方切換模式與提議螢幕排列" : "本次允許對方切換顯示模式",
                    isOn: Binding(get: { app.allowWindowsModes }, set: { app.setWorkspaceAccess($0) })
                )
                .disabled(
                    !app.allowWindowsModes
                        && (!app.macModeTargetReady || !app.screenCaptureGranted || app.switchingMode))
                if let draft = app.layoutProposal {
                    Text("對方建議的新排列")
                    if let layout = try? JSONDecoder().decode(AppState.Arrangement.self, from: Data(draft.utf8)) {
                        ForEach(layout.blocks) { b in
                            Text("\(app.displayName(for:b))，(\(b.x), \(b.y))").font(.caption)
                        }
                    }
                    HStack {
                        Button("停止控制並套用") { app.acceptProposal() }.disabled(app.switchingMode)
                        Button("拒絕") { app.layoutProposal = nil }
                    }
                }
                Hint(app.allowWindowsModes ? "對方可在首頁或螢幕頁切換。停止控制或斷線時取消授權。" : "允許後，對方能在所選螢幕啟動\(WorkspaceUI.macMode)。")
            }
            if app.windowsDeskRequest && app.controlling && app.deskStatus == nil {
                HStack {
                    Text("對方要求操作本機與延伸桌面").fixedSize(horizontal: false, vertical: true)
                    Button("允許本次控制本機") { app.enableDesk() }.disabled(app.remoteOwnership || app.switchingMode)
                    Button("拒絕") { app.windowsDeskRequest = false }
                }
            }
            if let status = app.deskStatus {
                HStack {
                    Hint(status)
                    Spacer()
                    Button(WorkspaceUI.stopDualInput) { app.input.stopDesk() }
                }
            } else if !app.windowsDeskRequest && app.controlling && app.sessionRoles?.send_input == true
                && app.videoSupported
            {
                if let release = AppRelease(app.peerAppVersion), release >= AppRelease("0.14.5")! {
                    Button(WorkspaceUI.startDualInput) { confirmDesk = true }
                        .disabled(app.remoteOwnership || app.switchingMode)
                        .confirmationDialog(
                            "允許對方操作本機與延伸桌面？", isPresented: $confirmDesk, titleVisibility: .visible
                        ) {
                            Button("僅允許本次") {
                                app.enableDesk()
                            }
                            Button("取消", role: .cancel) {}
                        } message: {
                            Text("請在對方電腦確認，再從藍邊進入。鍵盤跟隨游標。Windows 按 Esc 或 Mac 按 Ctrl＋Option＋Escape 結束。")
                        }
                } else {
                    Hint("雙向鍵鼠需要對方使用 ShareScreen 0.14.5 以上。")
                }
            }
            if app.workspaceIssue == nil { Hint(app.connectionMessage) }
            if app.videoSupported {
                Divider()
                HStack {
                    Text("顯示模式").font(.headline)
                    if app.switchingMode {
                        ProgressView().controlSize(.small)
                        Text("切換中…").foregroundStyle(.secondary)
                    }
                    Spacer()
                }
                HStack(spacing: WorkspaceUI.gutter) {
                    ModeOption(
                        title: WorkspaceUI.windowsMode, detail: WorkspaceUI.windowsHint, symbol: "display.2",
                        selected: !macActive && !app.switchingMode,
                        enabled: !app.switchingMode && !(app.preferredMode == "windows" && idle)
                    ) { app.chooseWindowsMode() }
                    ModeOption(
                        title: WorkspaceUI.macMode, detail: WorkspaceUI.macHint, symbol: "rectangle.on.rectangle",
                        selected: macActive, enabled: canStartMac
                    ) { app.startMacMode() }
                }
                if app.connectionState == "connected" {
                    Picker(
                        "延伸到哪個螢幕", selection: Binding(get: { app.receiverMonitor }, set: { app.selectReceiver($0) })
                    ) {
                        Text("選擇接收螢幕").tag("")
                        ForEach(app.remoteMonitors) { monitor in
                            Text("\(app.monitorName(monitor))，\(monitor.width)×\(monitor.height)").tag(monitor.id)
                        }
                    }.disabled(app.switchingMode || macActive)
                }
                macModeHint
                if macActive {
                    // What the extension is doing right now, without opening the details window.
                    Label(app.cursorOverlayMessage, systemImage: "cursorarrow").font(.caption).foregroundStyle(
                        .secondary)
                    Label(app.virtualDisplayPlacementMessage, systemImage: "rectangle.on.rectangle")
                        .font(.caption).foregroundStyle(.secondary)
                }
                if app.videoPhase != "off" {
                    // The selected option already says WorkspaceUI.windowsMode; only progress and errors add information.
                    Hint(WorkspaceIssue.explain(app.videoMessage)?.title ?? app.videoMessage)
                }
                DisclosureGroup("模式說明與限制") {
                    Hint("延伸桌面一次使用一個螢幕，影像為 \(app.displayStream.profile.label)，保持比例置中，必要時留黑邊。其餘螢幕維持原桌面。")
                    Hint("不限定螢幕品牌或筆電／桌機；合計最多 8 個螢幕。")
                }.font(.callout)
            } else {
                Hint("對方支援鍵鼠控制，未提供\(WorkspaceUI.macMode)。")
            }
            DisclosureGroup("游標與捲動速度") { SpeedControls(app: app) }.font(.callout)
        }
    }

    private var peerName: String { app.peerDisplayName.isEmpty ? WorkspaceUI.pairedDevices : app.peerDisplayName }

    /// Says why Mac mode cannot start, with the one action that fixes it.
    @ViewBuilder private var macModeHint: some View {
        if !app.videoSupported {
            Hint(
                app.peerPlatform == "macos"
                    ? "對方 Mac 未允許接收畫面。請對方停止共享，勾選「本次也允許對方傳送畫面」後重新開始。"
                    : "目前的接收端版本不支援延伸桌面，請更新對方的 ShareScreen。")
        } else if app.remoteMonitors.isEmpty {
            HStack {
                Hint("尚未取得對方螢幕資訊。")
                Button("重新載入", action: openArrangement).controlSize(.small)
            }
        } else if !app.screenCaptureGranted {
            HStack {
                Hint("延伸桌面需要螢幕錄製權限；鍵鼠控制不受影響。")
                Button("開啟設定") { app.openPermissionSettings(screenCapture: true) }.controlSize(.small)
            }
        } else if app.receiverMonitor.isEmpty && idle {
            Hint("先選擇接收螢幕，再切換到「延伸桌面」。")
        }
    }
}

/// A large two-line choice. The selected one is filled; a disabled one is dimmed.
private struct ModeOption: View {
    let title: String
    let detail: String
    let symbol: String
    let selected: Bool
    let enabled: Bool
    let action: () -> Void
    var body: some View {
        Button(action: action) {
            HStack(spacing: 10) {
                Image(systemName: symbol).font(.title2).frame(width: 30)
                VStack(alignment: .leading, spacing: 2) {
                    Text(title).fontWeight(.semibold)
                    Text(detail).font(.caption).foregroundStyle(.secondary)
                }
                Spacer()
                if selected { Image(systemName: "checkmark.circle.fill").foregroundStyle(WorkspacePalette.accent) }
            }
            .padding(12).frame(maxWidth: .infinity, alignment: .leading)
            .background(
                RoundedRectangle(cornerRadius: 10).fill(
                    selected ? WorkspacePalette.accent.opacity(0.14) : Color.secondary.opacity(0.07))
            )
            .overlay(
                RoundedRectangle(cornerRadius: 10).stroke(
                    selected ? WorkspacePalette.accent : Color.secondary.opacity(0.2), lineWidth: selected ? 1.5 : 1)
            )
            .contentShape(RoundedRectangle(cornerRadius: 10))
        }
        .buttonStyle(.plain).disabled(!enabled || selected).opacity(enabled || selected ? 1 : 0.5)
        .accessibilityLabel("\(title)，\(detail)").accessibilityAddTraits(selected ? .isSelected : [])
    }
}

struct ArrangementCard: View {
    @ObservedObject var app: AppState
    let openArrangement: () -> Void
    var body: some View {
        DashboardCard {
            HStack {
                Text(WorkspaceUI.arrangeTitle).font(.headline)
                Spacer()
                Button(WorkspaceUI.adjustArrangement, action: openArrangement).disabled(app.switchingMode)
            }
            if app.blocks.isEmpty {
                Hint("尚未取得螢幕資訊。按「調整排列」重新偵測。")
            } else {
                ScreenMapPreview(app: app)
            }
            Hint(app.demoMode ? "離線預覽，對方螢幕為示範；連線後會載入實際螢幕。" : "綠色邊線是游標可以跨越的位置。")
            if !app.nearGaps.isEmpty {
                Label("螢幕之間有小縫隙，游標無法跨越。請到「調整排列」按「貼齊此邊」。", systemImage: "exclamationmark.triangle")
                    .font(.caption).foregroundStyle(.orange)
            }
        }
    }
}
