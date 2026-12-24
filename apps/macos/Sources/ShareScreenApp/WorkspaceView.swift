import AppKit
import Combine
import SwiftUI

enum WorkspaceTab: Hashable { case workspace, displays, devices, settings, advanced }

/// Main window. The first tab answers, in order: is setup complete, which mode
/// is in use, and how the screens are arranged. Daily settings and rarely used
/// tools live in their own tabs.
struct WorkspaceView: View {
    @ObservedObject var app: AppState
    @Environment(\.openWindow) private var openWindow
    @State private var tab = WorkspaceView.initialTab
    @State private var showPairing = false
    @State private var showDevices = false
    private let permissionTimer = Timer.publish(every: 2, on: .main, in: .common).autoconnect()

    var body: some View {
        let presentation = app.workspacePresentation
        HStack(spacing: 8) {
            WorkspaceSidebar(tab: $tab)
            VStack(alignment: .leading, spacing: 0) {
                toolbar(presentation).padding(.horizontal, 12)
                Group {
                    switch tab {
                    case .workspace:
                        ScrollView { workspace(presentation).padding(20) }
                    case .displays:
                        page(WorkspaceUI.displays, action: AnyView(Button("識別 Mac 螢幕") { identifyScreens() })) {
                            if presentation.setupComplete && !app.receiverVisible && !app.reverseRequested
                                && !app.textSession
                            {
                                SessionCard(
                                    app: app, performNextStep: performNextStep, openArrangement: openArrangement)
                            }
                            ArrangementCard(app: app, openArrangement: openArrangement)
                        }
                    case .devices:
                        ScrollView { DevicesTab(app: app, host: app.hostReceiver, pair: startPairing).padding(20) }
                    case .settings:
                        page(WorkspaceUI.settings) { SettingsTab(app: app) }
                    case .advanced:
                        page(WorkspaceUI.diagnostics) {
                            AdvancedTab(app: app, pairAnother: startPairing) { openWindow(id: "connection-status") }
                        }
                    }
                }.frame(maxWidth: .infinity, maxHeight: .infinity)
            }
        }
        .padding(8)
        .frame(minWidth: 860, minHeight: 600)
        .onAppear { app.refreshPermissions() }
        .onReceive(permissionTimer) { _ in app.refreshPermissionsInBackground() }
        .onReceive(NotificationCenter.default.publisher(for: NSApplication.didBecomeActiveNotification)) { _ in
            if !app.controlling { app.refreshPermissionsInBackground() }
        }
        .onChange(of: app.pairingPhase) { phase in if phase == "complete" { showPairing = false } }
    }

    /// A scrolling page with the shared title row.
    private func page<Content: View>(
        _ title: String, action: AnyView? = nil, @ViewBuilder content: () -> Content
    ) -> some View {
        ScrollView {
            VStack(alignment: .leading, spacing: WorkspaceUI.sectionGap) {
                PageTitle(title) { action }
                content()
            }.padding(20)
        }
    }

    @ViewBuilder private func toolbar(_ presentation: WorkspacePresentation) -> some View {
        if app.receiverVisible {
            let host = app.hostReceiver
            WorkspaceToolbar(
                status: ReceiverHeader.label(host.phase),
                tone: host.phase == "connected" ? .active : host.phase == "idle" ? .neutral : .busy,
                stopLabel: host.phase == "idle" ? nil : WorkspaceUI.stopSharing, stop: { host.stop() }
            ) { openWindow(id: "connection-status") }
        } else {
            WorkspaceToolbar(
                status: presentation.badge, tone: presentation.tone, stopLabel: app.remoteStopLabel,
                stop: app.stopRemoteActivity
            ) { openWindow(id: "connection-status") }
        }
    }

    private var connectionModel: ConnectionModel {
        if app.receiverVisible {
            let host = app.hostReceiver
            return .receiver(
                phase: host.phase, requester: host.name, code: host.code, controlling: host.controlling)
        }
        let snapshot = app.networkSnapshot
        let rtt = (snapshot?.rtt_age_ms ?? .max) <= 15_000 ? snapshot?.rtt_ms : nil
        return .controller(
            peerName: app.peerDisplayName, peerPlatform: app.peerPlatform, paired: !app.expectedFingerprint.isEmpty,
            pairing: ["connecting", "waiting_approval"].contains(app.pairingPhase), connection: app.connectionState,
            controlling: app.controlling, address: app.remoteAddress, rtt: rtt, peerLocked: app.peerLocked)
    }

    private var stages: [(String, StageProgress.Mark)] {
        let paired = !app.expectedFingerprint.isEmpty
        if app.receiverVisible {
            return StageProgress.receiver(phase: app.hostReceiver.phase, paired: !app.hostReceiver.peers.isEmpty)
        }
        return StageProgress.controller(
            paired: paired, connected: app.connectionState == "connected", controlling: app.controlling)
    }

    @ViewBuilder private func workspace(_ presentation: WorkspacePresentation) -> some View {
        VStack(alignment: .leading, spacing: WorkspaceUI.sectionGap) {
            HStack(spacing: 16) {
                Text(WorkspaceUI.home).font(.system(size: WorkspaceUI.fontTitle, weight: .semibold))
                WorkspaceRoleSwitch(app: app, host: app.hostReceiver)
                Spacer()
                StageRow(stages: stages)
            }
            ConnectionDiagram(model: connectionModel)
            if !app.receiverVisible, let update = app.peerUpdate, let message = update.message {
                DashboardCard {
                    Label("Windows 可以更新", systemImage: "arrow.down.circle").font(.headline)
                    Text(message).fixedSize(horizontal: false, vertical: true)
                    if update.phase == "sending" {
                        ProgressView(value: Double(update.done), total: Double(max(update.size, 1)))
                            .accessibilityLabel("傳送更新到 Windows")
                    }
                }
            }
            if app.receiverVisible {
                ReceiverCard(app: app, host: app.hostReceiver)
            } else if app.reverseRequested {
                DashboardCard {
                    Label(app.connectionMessage, systemImage: "keyboard").font(.headline)
                    Hint("Windows 端可在控制視窗按 F8 使用右側邊界，或按一下開始控制。按 Esc 或切換視窗會暫停；Mac 按 Ctrl＋Option＋Escape 可立即結束。")
                    Hint("本次只控制主螢幕，不傳送畫面與剪貼簿。")
                    HStack {
                        Button("結束控制") { app.disconnect() }
                        Button("切回本機主控") { app.connect() }
                    }
                }
            } else if app.textSession {
                DashboardCard {
                    Label("本機 ↔ 對方，僅剪貼簿", systemImage: "doc.on.clipboard").font(.headline)
                    Toggle("與對方共用剪貼簿", isOn: $app.clipboardSync)
                        .onChange(of: app.clipboardSync) { _ in app.updateClipboardSync() }
                    Hint(app.clipboardSync ? "文字上限 256 KiB，PNG 圖片 4 MiB。可在設定傳送檔案。" : "已暫停同步，連線仍保留。")
                    Hint("本次連線無法控制鍵鼠或傳送畫面。若要恢復，請中斷後到「\(WorkspaceUI.diagnostics)」頁關閉「下次只連線共用剪貼簿」。")
                    Button("中斷連線") { app.disconnect() }
                }
            } else {
                if let issue = app.workspaceIssue {
                    IssueBanner(issue: issue) { perform(issue) }
                }
                if (!presentation.setupComplete || showPairing || showDevices) && !Self.previewSession {
                    SetupCard(
                        app: app, presentation: presentation, showPairing: $showPairing, showDevices: $showDevices,
                        performNextStep: performNextStep, openSettings: { tab = .advanced })
                }
                if presentation.setupComplete || Self.previewSession {
                    SessionCard(app: app, performNextStep: performNextStep, openArrangement: openArrangement)
                }
                if presentation.setupComplete || Self.previewSession {
                    ArrangementCard(app: app, openArrangement: openArrangement)
                }
            }
        }
    }

    /// Debug builds can open on another tab so each one can be inspected without input automation.
    private static var initialTab: WorkspaceTab {
        #if DEBUG
            switch ProcessInfo.processInfo.environment["SHARESCREEN_UI_TAB"] {
            case "devices": return .devices
            case "displays": return .displays
            case "settings": return .settings
            case "advanced": return .advanced
            default: return .workspace
            }
        #else
            return .workspace
        #endif
    }

    private static var previewSession: Bool {
        #if DEBUG
            return ProcessInfo.processInfo.environment["SHARESCREEN_UI_TAB"] == "session"
        #else
            return false
        #endif
    }

    private func startPairing() {
        showPairing = true
        tab = .workspace
        app.findWindows()
    }

    private func performNextStep() {
        switch app.setupReadiness.step {
        case .pair: startPairing()
        case .connect: app.connect()
        case .arrange: openArrangement()
        case .permission: app.openPermissionSettings()
        case .ready: app.startControl()
        case .controlling: app.stopControl()
        case .pairing, .connecting, .switching: break
        }
    }

    private func openArrangement() {
        if !app.controlling && ["off", "error"].contains(app.videoPhase) { app.loadRemoteLayout() }
        openWindow(id: "arrange")
    }

    private func perform(_ issue: WorkspaceIssue) {
        switch issue.action {
        case .retryConnection: app.connect()
        case .retryExtension: app.startMacMode()
        case .reviewPairing: tab = .advanced
        case .checkUpdates: ReleaseCheck.start()
        }
    }
}

/// A problem with one clear way forward, shown above everything else.
private struct IssueBanner: View {
    let issue: WorkspaceIssue
    let action: () -> Void
    var body: some View {
        HStack(alignment: .top, spacing: 10) {
            Image(systemName: "exclamationmark.triangle.fill").foregroundStyle(.orange)
            VStack(alignment: .leading, spacing: 4) {
                Text(issue.title).font(.headline)
                Text(issue.detail).font(.callout).fixedSize(horizontal: false, vertical: true)
            }
            Spacer()
            Button(issue.action.rawValue, action: action)
        }
        .padding(14)
        .background(RoundedRectangle(cornerRadius: 12).fill(Color.orange.opacity(0.12)))
        .overlay(RoundedRectangle(cornerRadius: 12).stroke(Color.orange.opacity(0.35)))
    }
}

extension WorkspacePresentation.Tone {
    var color: Color {
        switch self {
        case .neutral: return .secondary
        case .busy: return .accentColor
        case .ready: return .green
        case .active: return .accentColor
        case .warning: return .orange
        }
    }
}

struct DashboardCard<Content: View>: View {
    @ViewBuilder var content: Content
    var body: some View {
        VStack(alignment: .leading, spacing: 14) { content }
            .frame(maxWidth: .infinity, alignment: .leading).padding(WorkspaceUI.cardPadding)
            .background(RoundedRectangle(cornerRadius: WorkspaceUI.radiusCard).fill(WorkspacePalette.card))
            .overlay(RoundedRectangle(cornerRadius: WorkspaceUI.radiusCard).stroke(WorkspacePalette.line))
    }
}

/// Secondary explanatory text used throughout the workspace.
struct Hint: View {
    let text: String
    init(_ text: String) { self.text = text }
    var body: some View {
        Text(text).font(.caption).foregroundStyle(.secondary).fixedSize(horizontal: false, vertical: true)
    }
}

private struct ReceiverHeader: View {
    @ObservedObject var host: ReceiverState
    static func label(_ phase: String) -> String {
        switch phase {
        case "connected": return WorkspaceUI.phaseConnected
        case "waiting": return WorkspaceUI.phaseWaiting
        case "idle": return "未啟用"
        default: return WorkspaceUI.phasePairing
        }
    }
    var body: some View {
        HStack {
            Label("ShareScreen，接收端", systemImage: "display").font(.title3).bold()
            Spacer()
            Text(Self.label(host.phase))
        }.padding(.horizontal, 20).padding(.top, 16).padding(.bottom, 10)
    }
}
