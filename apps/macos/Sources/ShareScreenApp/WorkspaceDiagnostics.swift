import SwiftUI

struct SectionHeading: View {
    let title: String
    let icon: String
    init(_ title: String, icon: String) {
        self.title = title
        self.icon = icon
    }
    var body: some View {
        HStack(spacing: 10) {
            Image(systemName: icon).foregroundStyle(WorkspacePalette.accent)
                .frame(width: 30, height: 30)
                .background(WorkspacePalette.accent.opacity(0.1), in: RoundedRectangle(cornerRadius: 8))
            Text(title).font(.headline)
        }.accessibilityElement(children: .combine)
    }
}

struct WorkspaceSections: View {
    let titles: [String]
    @Binding var selection: Int
    var body: some View {
        HStack(spacing: 4) {
            ForEach(titles.indices, id: \.self) { index in
                let selected = index == selection
                Button {
                    selection = index
                } label: {
                    Text(titles[index]).fontWeight(selected ? .semibold : .regular)
                        .frame(maxWidth: .infinity, minHeight: WorkspaceUI.tabHeight)
                        .background(RoundedRectangle(cornerRadius: 8).fill(selected ? WorkspacePalette.accent : .clear))
                        .foregroundStyle(selected ? Color.white : Color.primary)
                        .contentShape(Rectangle())
                }.buttonStyle(.plain).accessibilityAddTraits(selected ? .isSelected : [])
            }
        }
    }
}

struct DiagnosticTabs: View {
    @Binding var section: Int
    var body: some View {
        WorkspaceSections(titles: [WorkspaceUI.overview, WorkspaceUI.network, WorkspaceUI.debug], selection: $section)
    }
}

struct DiagnosticOverview: View {
    @ObservedObject var app: AppState
    @State private var tick = 0

    private func metric(_ title: String, value: Double?, unit: String) -> some View {
        VStack(alignment: .leading, spacing: 7) {
            Text(title).font(.callout).foregroundStyle(.secondary)
            HStack(alignment: .firstTextBaseline, spacing: 4) {
                Text(value.map { String(format: "%.1f", $0) } ?? "—")
                    .font(.title2.weight(.semibold)).monospacedDigit()
                Text(unit).font(.caption).foregroundStyle(.secondary)
            }
        }.frame(maxWidth: .infinity, alignment: .leading)
    }

    var body: some View {
        let _ = tick
        let connected = app.connectionState == .connected
        let snapshot = connected ? app.networkSnapshot : nil
        let fresh = (snapshot?.report_age_ms ?? 0) <= 15000
        let active = connected && app.videoPhase == .active
        let receiver = snapshot?.receiver
        let matching = active && fresh && receiver?.stream_id == app.activeStreamID
        VStack(alignment: .leading, spacing: 14) {
            DashboardCard {
                SectionHeading(app.workspacePresentation.headline, icon: "waveform.path.ecg")
                HStack(spacing: 14) {
                    metric(WorkspaceUI.rtt, value: fresh ? snapshot?.rtt_ms : nil, unit: "ms")
                    Divider()
                    metric(WorkspaceUI.sent, value: active ? snapshot?.video_written_fps : nil, unit: "fps")
                    Divider()
                    metric(
                        WorkspaceUI.received,
                        value: matching ? receiver.map { Double($0.received_fps_milli) / 1000 } : nil,
                        unit: "fps")
                    Divider()
                    metric(
                        WorkspaceUI.painted,
                        value: matching ? receiver.map { Double($0.painted_fps_milli) / 1000 } : nil,
                        unit: "fps")
                }.fixedSize(horizontal: false, vertical: true)
                Divider()
                if let issue = app.workspaceIssue {
                    Label(issue.title, systemImage: "exclamationmark.triangle").foregroundStyle(.orange)
                    Hint(issue.detail)
                } else if active {
                    Text(app.displayStream.profile.label).font(.callout)
                    Hint(matching ? "捲動時比較各階段幀率。靜止畫面可能暫停更新。" : WorkspaceUI.metricsWaiting)
                } else {
                    Hint(connected ? WorkspaceUI.metricsIdle : "請先到首頁連線。尚無量測的欄位會顯示破折號。")
                }
            }
            DashboardCard {
                SectionHeading("本機狀態", icon: WorkspaceUI.iconThisPC)
                LabeledContent("鍵鼠控制", value: app.accessibilityGranted ? "已授權" : "待授權")
                LabeledContent("螢幕錄製", value: app.screenCaptureGranted ? "已授權" : "待授權")
                Text(app.peerVersionMessage).font(.callout).foregroundStyle(.secondary)
            }
        }.onReceive(app.telemetry) { _ in tick &+= 1 }
    }
}

enum WorkspacePalette {
    static func color(_ rgb: Int) -> Color { Color(nsColor(rgb)) }
    static func nsColor(_ rgb: Int) -> NSColor {
        NSColor(
            srgbRed: CGFloat(rgb >> 16) / 255, green: CGFloat((rgb >> 8) & 255) / 255, blue: CGFloat(rgb & 255) / 255,
            alpha: 1)
    }
    /// The dark or light value, following the system appearance (0.15).
    static func themed(_ dark: Int, _ light: Int) -> Color {
        Color(
            NSColor(name: nil) { appearance in
                nsColor(isDark(appearance) ? dark : light)
            })
    }
    static func isDark(_ appearance: NSAppearance) -> Bool {
        appearance.bestMatch(from: [
            .aqua, .darkAqua, .accessibilityHighContrastAqua, .accessibilityHighContrastDarkAqua,
        ])
        .map { [.darkAqua, .accessibilityHighContrastDarkAqua].contains($0) } ?? false
    }
    static let accent = themed(WorkspaceUI.colorAccent, WorkspaceUI.colorAccentLight)
    static let accentInk = themed(WorkspaceUI.colorAccentInk, WorkspaceUI.colorAccentInkLight)
    static let window = themed(WorkspaceUI.colorWindow, WorkspaceUI.colorWindowLight)
    static let card = themed(WorkspaceUI.colorCard, WorkspaceUI.colorCardLight)
    static let line = themed(WorkspaceUI.colorLine, WorkspaceUI.colorLineLight)
}

/// The workspace follows the system appearance, the same as the Windows app (0.15).
struct WorkspaceTheme: ViewModifier {
    func body(content: Content) -> some View {
        content
            .background(WorkspacePalette.window)
            .tint(WorkspacePalette.accent)
    }
}
