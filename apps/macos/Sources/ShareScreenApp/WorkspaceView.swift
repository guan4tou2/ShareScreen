import AppKit
import Combine
import SwiftUI

enum WorkspaceTab: Hashable { case workspace, settings, advanced }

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
        VStack(alignment: .leading, spacing: 0) {
            WorkspaceHeader(presentation: presentation) { openWindow(id: "connection-status") }
            TabView(selection: $tab) {
                ScrollView { workspace(presentation).padding(20) }
                    .tabItem { Label("工作區", systemImage: "display.2") }.tag(WorkspaceTab.workspace)
                ScrollView { SettingsTab(app: app).padding(20) }
                    .tabItem { Label("設定", systemImage: "gearshape") }.tag(WorkspaceTab.settings)
                ScrollView {
                    AdvancedTab(app: app, pairAnother: startPairing) { openWindow(id: "connection-status") }
                        .padding(20)
                }
                .tabItem { Label("進階", systemImage: "wrench.and.screwdriver") }.tag(WorkspaceTab.advanced)
            }
            Text("Ctrl＋Option＋Escape 隨時停止遠端控制").font(.caption).foregroundStyle(.secondary)
                .frame(maxWidth: .infinity).padding(.vertical, 10)
        }
        .frame(minWidth: 640, minHeight: 540)
        .onAppear { app.refreshPermissions() }
        .onReceive(permissionTimer) { _ in app.refreshPermissions() }
        .onReceive(NotificationCenter.default.publisher(for: NSApplication.didBecomeActiveNotification)) { _ in
            app.refreshPermissions()
        }
        .onChange(of: app.pairingPhase) { phase in if phase == "complete" { showPairing = false } }
    }

    @ViewBuilder private func workspace(_ presentation: WorkspacePresentation) -> some View {
        VStack(alignment: .leading, spacing: 14) {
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
            ArrangementCard(app: app, openArrangement: openArrangement)
        }
    }

    /// Debug builds can open on another tab so each one can be inspected without input automation.
    private static var initialTab: WorkspaceTab {
        #if DEBUG
            switch ProcessInfo.processInfo.environment["SHARESCREEN_UI_TAB"] {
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
        case "重試連線": app.connect()
        case "重試延伸模式": app.startMacMode()
        default: tab = .advanced
        }
    }
}

private struct WorkspaceHeader: View {
    let presentation: WorkspacePresentation
    let openStatus: () -> Void
    var body: some View {
        HStack(spacing: 12) {
            Image(systemName: presentation.menuSymbol).font(.title).foregroundStyle(presentation.tone.color)
                .frame(width: 40)
            VStack(alignment: .leading, spacing: 3) {
                Text(presentation.headline).font(.title3).bold()
                Text("ShareScreen").font(.caption).foregroundStyle(.secondary)
            }
            Spacer()
            StatusPill(text: presentation.badge, tone: presentation.tone)
            Button("連線詳情", action: openStatus)
        }
        .padding(.horizontal, 20).padding(.top, 16).padding(.bottom, 10)
        .accessibilityElement(children: .combine)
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
            Button(issue.action, action: action)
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

struct StatusPill: View {
    let text: String
    let tone: WorkspacePresentation.Tone
    var body: some View {
        HStack(spacing: 5) {
            if tone == .busy {
                ProgressView().controlSize(.mini)
            } else {
                Circle().fill(tone.color).frame(width: 7, height: 7)
            }
            Text(text).font(.caption).fontWeight(.medium)
        }
        .padding(.horizontal, 9).padding(.vertical, 4)
        .background(Capsule().fill(tone.color.opacity(0.14)))
        .accessibilityElement(children: .combine)
        .accessibilityLabel("狀態：\(text)")
    }
}

struct DashboardCard<Content: View>: View {
    @ViewBuilder var content: Content
    var body: some View {
        VStack(alignment: .leading, spacing: 12) { content }
            .frame(maxWidth: .infinity, alignment: .leading).padding(16)
            .background(RoundedRectangle(cornerRadius: 12).fill(Color(nsColor: .controlBackgroundColor)))
            .overlay(RoundedRectangle(cornerRadius: 12).stroke(Color.secondary.opacity(0.15)))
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
