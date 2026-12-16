import SwiftUI

/// Shown once setup is complete: start or stop control and choose the mode.
struct SessionCard: View {
    @ObservedObject var app: AppState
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
                    .buttonStyle(.borderedProminent).keyboardShortcut(.defaultAction).controlSize(.large)
                    .disabled(readiness.busy)
                if app.resumeAvailable && app.arrangementReady && !app.controlling {
                    Button(app.preferredMode == "mac" ? "繼續 Mac 延伸工作區" : "繼續 Windows 控制") { app.continueWorkspace() }
                        .disabled(
                            !app.accessibilityGranted || (app.preferredMode == "mac" && !app.screenCaptureGranted))
                }
                Spacer()
                if app.videoSupported && app.sessionRoles?.send_input == true && !app.controlling && idle
                    && !app.checkingLink
                    && app.expectedFingerprint.count == 64
                {
                    Button("讓 Windows 控制 Mac") { confirmReverse = true }
                        .disabled(!app.accessibilityGranted)
                        .confirmationDialog(
                            "允許已配對的 Windows 操作這台 Mac？", isPresented: $confirmReverse, titleVisibility: .visible
                        ) {
                            Button("僅允許本次") { app.allowWindowsControl() }
                            Button("取消", role: .cancel) {}
                        } message: {
                            Text("將中斷目前連線並交換鍵鼠方向。對方可操作 Mac 主螢幕，請勿在控制期間開啟敏感資料。按 Ctrl＋Option＋Escape 結束。")
                        }
                }
                Button("中斷連線") { app.disconnect() }
            }
            if app.workspaceIssue == nil { Hint(app.connectionMessage) }
            if app.videoSupported {
                Divider()
                HStack {
                    Text("顯示模式").font(.headline)
                    if app.switchingMode { ProgressView().controlSize(.small) }
                    Spacer()
                }
                HStack(spacing: 10) {
                    ModeOption(
                        title: "Windows 模式", detail: "所有 Windows 螢幕顯示 Windows", symbol: "pc",
                        selected: !macActive && !app.switchingMode,
                        enabled: !app.switchingMode && !(app.preferredMode == "windows" && idle)
                    ) { app.chooseWindowsMode() }
                    ModeOption(
                        title: "Mac 延伸模式", detail: "一個螢幕變成 Mac 的延伸桌面", symbol: "macwindow.on.rectangle",
                        selected: macActive, enabled: canStartMac
                    ) { app.startMacMode() }
                }
                if app.connectionState == "connected" {
                    Picker(
                        "延伸到哪個螢幕", selection: Binding(get: { app.receiverMonitor }, set: { app.selectReceiver($0) })
                    ) {
                        Text("選擇接收螢幕").tag("")
                        ForEach(app.remoteMonitors) { monitor in
                            Text("\(app.monitorName(monitor)) · \(monitor.width)×\(monitor.height)").tag(monitor.id)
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
                    // The selected option already says "Windows 模式"; only progress and errors add information.
                    Hint(WorkspaceIssue.explain(app.videoMessage)?.title ?? app.videoMessage)
                }
                DisclosureGroup("模式說明與限制") {
                    Hint("Mac 延伸模式一次使用一個螢幕，影像為 \(app.streamProfile.label)，保持比例置中，必要時留黑邊。其餘螢幕維持 Windows。")
                    Hint("不限定螢幕品牌或筆電／桌機；合計最多 8 個螢幕。")
                }.font(.callout)
            } else {
                Hint("對方支援鍵鼠控制，未提供延伸畫面。")
            }
            DisclosureGroup("游標與捲動速度") { SpeedControls(app: app) }.font(.callout)
        }
    }

    private var peerName: String { app.peerDisplayName.isEmpty ? "已配對裝置" : app.peerDisplayName }

    /// Says why Mac mode cannot start, with the one action that fixes it.
    @ViewBuilder private var macModeHint: some View {
        if !app.videoSupported {
            Hint("目前的 Windows 版本不支援延伸桌面，請更新 Windows 上的 ShareScreen。")
        } else if app.remoteMonitors.isEmpty {
            HStack {
                Hint("尚未取得 Windows 螢幕資訊。")
                Button("重新載入", action: openArrangement).controlSize(.small)
            }
        } else if !app.screenCaptureGranted {
            HStack {
                Hint("Mac 延伸模式需要螢幕錄製權限；鍵鼠控制不受影響。")
                Button("開啟設定") { app.openPermissionSettings(screenCapture: true) }.controlSize(.small)
            }
        } else if app.receiverMonitor.isEmpty && idle {
            Hint("先選擇要顯示 Mac 的螢幕，再切換到 Mac 延伸模式。")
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
                if selected { Image(systemName: "checkmark.circle.fill").foregroundStyle(Color.accentColor) }
            }
            .padding(12).frame(maxWidth: .infinity, alignment: .leading)
            .background(
                RoundedRectangle(cornerRadius: 10).fill(
                    selected ? Color.accentColor.opacity(0.14) : Color.secondary.opacity(0.07))
            )
            .overlay(
                RoundedRectangle(cornerRadius: 10).stroke(
                    selected ? Color.accentColor : Color.secondary.opacity(0.2), lineWidth: selected ? 1.5 : 1)
            )
            .contentShape(RoundedRectangle(cornerRadius: 10))
        }
        .buttonStyle(.plain).disabled(!enabled && !selected).opacity(enabled || selected ? 1 : 0.5)
        .accessibilityLabel("\(title)，\(detail)").accessibilityAddTraits(selected ? .isSelected : [])
    }
}

struct ArrangementCard: View {
    @ObservedObject var app: AppState
    let openArrangement: () -> Void
    var body: some View {
        DashboardCard {
            HStack {
                Text("螢幕排列").font(.headline)
                Spacer()
                Button("調整排列", action: openArrangement).disabled(app.switchingMode)
            }
            if app.blocks.isEmpty {
                Hint("尚未取得螢幕資訊。按「調整排列」重新偵測。")
            } else {
                ScreenMapPreview(app: app)
            }
            Hint(app.demoMode ? "離線預覽，Windows 螢幕為示範；連線後會載入實際螢幕。" : "綠色邊線是游標可以跨越的位置。")
            if !app.nearGaps.isEmpty {
                Label("螢幕之間有小縫隙，游標無法跨越。請到「調整排列」按「貼齊此邊」。", systemImage: "exclamationmark.triangle")
                    .font(.caption).foregroundStyle(.orange)
            }
        }
    }
}
