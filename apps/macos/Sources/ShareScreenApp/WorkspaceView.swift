import AppKit
import Combine
import SwiftUI

/// Three tabs since 0.15: Home also lists the devices, Settings ends with the diagnostics.
enum WorkspaceTab: Hashable { case workspace, displays, settings }

/// Main window. The first tab answers, in order: is setup complete, which mode
/// is in use, and how the screens are arranged. Daily settings and rarely used
/// tools live in their own tabs.
struct WorkspaceView: View {
    @ObservedObject var app: AppState
    @Environment(\.openWindow) private var openWindow
    @State private var tab = WorkspaceView.initialTab
    @State private var showPairing = false
    @State private var showDevices = false
    /// Counts clicks on the status in the toolbar; each one expands and scrolls Settings to Diagnostics.
    @State private var revealDiagnostics = 0
    @State private var showDiagnosticsCard = WorkspaceView.initialExpandDiagnostics
    private let permissionTimer = Timer.publish(every: 2, on: .main, in: .common).autoconnect()

    var body: some View {
        let presentation = app.workspacePresentation
        HStack(spacing: 8) {
            WorkspaceSidebar(tab: $tab)
            VStack(alignment: .leading, spacing: 0) {
                toolbar(presentation).padding(.horizontal, 20)
                Group {
                    switch tab {
                    case .workspace:
                        ScrollView {
                            VStack(alignment: .leading, spacing: WorkspaceUI.sectionGap * 2) {
                                workspace(presentation)
                                DevicesTab(app: app, host: app.hostReceiver, pair: startPairing)
                            }.padding(20)
                        }
                    case .displays:
                        ScrollView {
                            Group {
                                if app.connectionState == .connected || app.controlling {
                                    ArrangementEditor(app: app)
                                } else {
                                    ScreensEmptyCard { tab = .workspace }
                                }
                            }.padding(20)
                        }
                    case .settings:
                        ScrollViewReader { proxy in
                            ScrollView {
                                VStack(alignment: .leading, spacing: WorkspaceUI.sectionGap) {
                                    SettingsTab(app: app)
                                    SettingsExpanderCard(
                                        WorkspaceUI.diagnostics, icon: WorkspaceUI.iconDiagnostics,
                                        summary: presentation.badge, expanded: $showDiagnosticsCard
                                    ) {
                                        AdvancedTab(app: app, pairAnother: startPairing) {
                                            openWindow(id: "connection-status")
                                        }
                                    }
                                    .id("diagnostics")
                                }.padding(20)
                            }
                            .onChange(of: revealDiagnostics) { _ in
                                showDiagnosticsCard = true
                                withAnimation { proxy.scrollTo("diagnostics", anchor: .top) }
                            }
                            .onAppear {
                                if revealDiagnostics > 0 {
                                    showDiagnosticsCard = true
                                    proxy.scrollTo("diagnostics", anchor: .top)
                                }
                            }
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
        .onChange(of: app.pairingPhase) { phase in if phase == .complete { showPairing = false } }
        .onChange(of: tab) { next in
            // The canvas loads the other computer's screens when it opens.
            if next == .displays && !app.controlling && app.videoPhase.isIdle { app.loadRemoteLayout() }
        }
        .onReceive(app.$requestedTab) { next in
            guard let next else { return }
            tab = next
            app.requestedTab = nil
        }
        .alert(
            item: Binding(
                get: { app.alertMessage.map { AlertItem(msg: $0) } },
                set: { app.alertMessage = $0?.msg }
            )
        ) { a in
            Alert(title: Text("ShareScreen"), message: Text(a.msg))
        }
    }

    /// A scrolling page with the shared title row.
    private var pageTitle: String {
        switch tab {
        case .workspace: return WorkspaceUI.home
        case .displays: return WorkspaceUI.displays
        case .settings: return WorkspaceUI.settings
        }
    }

    @ViewBuilder private var pageActions: some View {
        switch tab {
        case .workspace: StageRow(stages: stages)
        case .displays: Button("識別 Mac 螢幕") { identifyScreens() }
        case .settings: EmptyView()
        }
    }

    @ViewBuilder private func toolbar(_ presentation: WorkspacePresentation) -> some View {
        if app.receiverVisible {
            let host = app.hostReceiver
            WorkspaceToolbar(
                title: pageTitle, status: ReceiverHeader.label(host.phase),
                tone: host.phase == "connected" ? .active : host.phase == "idle" ? .neutral : .busy,
                stopLabel: host.phase == "idle" ? nil : WorkspaceUI.stopSharing, stop: { host.stop() },
                openStatus: showDiagnostics
            ) { pageActions }
        } else {
            WorkspaceToolbar(
                title: pageTitle, status: presentation.badge, tone: presentation.tone,
                stopLabel: app.remoteStopLabel, stop: app.stopRemoteActivity, openStatus: showDiagnostics
            ) { pageActions }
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
            pairing: app.pairingPhase.isBusy, connection: app.connectionState,
            controlling: app.controlling, address: app.remoteAddress, rtt: rtt, peerLocked: app.peerLocked)
    }

    private var stages: [(String, StageProgress.Mark)] {
        let paired = !app.expectedFingerprint.isEmpty
        if app.receiverVisible {
            return StageProgress.receiver(phase: app.hostReceiver.phase, paired: !app.hostReceiver.peers.isEmpty)
        }
        return StageProgress.controller(
            paired: paired, connected: app.connectionState == .connected, controlling: app.controlling)
    }

    @ViewBuilder private func workspace(_ presentation: WorkspacePresentation) -> some View {
        VStack(alignment: .leading, spacing: WorkspaceUI.sectionGap) {
            ConnectionDiagram(
                model: connectionModel, quality: app.receiverVisible ? nil : app.liveQuality,
                openDetails: { openWindow(id: "connection-status") })
            StandbyBanner(app: app, host: app.hostReceiver)
            if app.receiverVisible {
                ReceiverCard(app: app, host: app.hostReceiver)
            } else {
                if let issue = app.workspaceIssue {
                    IssueBanner(issue: issue) { perform(issue) }
                }
                if (!presentation.setupComplete || showPairing || showDevices) && !Self.previewSession {
                    SetupCard(
                        app: app, presentation: presentation, showPairing: $showPairing, showDevices: $showDevices,
                        performNextStep: performNextStep, openSettings: { tab = .settings })
                }
                if presentation.setupComplete || Self.previewSession {
                    SessionCard(app: app, performNextStep: performNextStep, openArrangement: openArrangement)
                }
                if app.connectionState == .connected && app.clipboardSync {
                    DashboardCard { FileTransferView(app: app) }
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
            case "displays", "arrange": return .displays
            case "settings", "advanced": return .settings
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

    private static var initialExpandDiagnostics: Bool {
        #if DEBUG
            return ProcessInfo.processInfo.environment["SHARESCREEN_UI_EXPAND_DIAGNOSTICS"] == "1"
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
        case .connect: app.connectAndControl()
        case .arrange: openArrangement()
        case .permission: app.openPermissionSettings()
        case .ready: app.startControl()
        case .controlling: app.stopControl()
        case .pairing, .connecting, .switching: break
        }
    }

    private func openArrangement() { tab = .displays }

    /// The status in the toolbar opens the diagnostics in Settings, not a second window.
    private func showDiagnostics() {
        tab = .settings
        revealDiagnostics += 1
    }

    private func perform(_ issue: WorkspaceIssue) {
        switch issue.action {
        case .retryConnection: app.connect()
        case .retryExtension: app.startMacMode()
        case .reviewPairing: tab = .settings
        case .checkUpdates: ReleasePage.open()
        }
    }
}

/// A problem with one clear way forward, shown above everything else.
private struct IssueBanner: View {
    let issue: WorkspaceIssue
    let action: () -> Void
    var body: some View {
        HStack(alignment: .top, spacing: 10) {
            Image(systemName: "exclamationmark.triangle.fill").foregroundStyle(WorkspacePalette.warn)
            VStack(alignment: .leading, spacing: 4) {
                Text(issue.title).font(.headline)
                Text(issue.detail).font(.callout).fixedSize(horizontal: false, vertical: true)
            }
            Spacer()
            Button(issue.action.rawValue, action: action)
        }
        .padding(14)
        .background(RoundedRectangle(cornerRadius: WorkspaceUI.radiusCard).fill(WorkspacePalette.warnTint))
        .overlay(RoundedRectangle(cornerRadius: WorkspaceUI.radiusCard).stroke(WorkspacePalette.warn.opacity(0.5)))
    }
}

extension WorkspacePresentation.Tone {
    var workspace: WorkspaceTone {
        switch self {
        case .neutral: return .idle
        case .busy, .active: return .accent
        case .ready: return .ok
        case .warning: return .warn
        }
    }
    var color: Color { workspace.ink }
}

/// The Screens page before a connection: the same card as Windows, since an arrangement only
/// takes effect once both computers are connected.
struct ScreensEmptyCard: View {
    let goHome: () -> Void
    var body: some View {
        DashboardCard {
            Text(WorkspaceUI.screensEmptyTitle).font(.system(size: WorkspaceUI.fontBody, weight: .semibold))
                .accessibilityAddTraits(.isHeader)
            Hint(WorkspaceUI.screensEmptyBody)
            Button(WorkspaceUI.goHomeConnect, action: goHome)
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
