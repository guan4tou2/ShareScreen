import AppKit
import SwiftUI

/// Every colour the workspace draws, by purpose, from scripts/workspace_ui.py. Use these, not
/// system colours, so the Mac and Windows apps match (docs/UI_GUIDELINES.md 4).
enum WorkspacePalette {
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
    static let window = themed(WorkspaceUI.colorWindow, WorkspaceUI.colorWindowLight)
    static let sidebar = themed(WorkspaceUI.colorSidebar, WorkspaceUI.colorSidebarLight)
    static let card = themed(WorkspaceUI.colorCard, WorkspaceUI.colorCardLight)
    static let hero = themed(WorkspaceUI.colorHero, WorkspaceUI.colorHeroLight)
    static let well = themed(WorkspaceUI.colorWell, WorkspaceUI.colorWellLight)
    static let hover = themed(WorkspaceUI.colorHover, WorkspaceUI.colorHoverLight)
    static let line = themed(WorkspaceUI.colorLine, WorkspaceUI.colorLineLight)
    static let ink = themed(WorkspaceUI.colorInk, WorkspaceUI.colorInkLight)
    static let muted = themed(WorkspaceUI.colorMuted, WorkspaceUI.colorMutedLight)
    static let accent = themed(WorkspaceUI.colorAccent, WorkspaceUI.colorAccentLight)
    static let accentHover = themed(WorkspaceUI.colorAccentHover, WorkspaceUI.colorAccentHoverLight)
    static let accentInk = themed(WorkspaceUI.colorAccentInk, WorkspaceUI.colorAccentInkLight)
    static let accentTint = themed(WorkspaceUI.colorAccentTint, WorkspaceUI.colorAccentTintLight)
    static let ok = themed(WorkspaceUI.colorOk, WorkspaceUI.colorOkLight)
    static let okTint = themed(WorkspaceUI.colorOkTint, WorkspaceUI.colorOkTintLight)
    static let warn = themed(WorkspaceUI.colorWarn, WorkspaceUI.colorWarnLight)
    static let warnTint = themed(WorkspaceUI.colorWarnTint, WorkspaceUI.colorWarnTintLight)
    static let danger = themed(WorkspaceUI.colorDanger, WorkspaceUI.colorDangerLight)
    static let dangerHover = themed(WorkspaceUI.colorDangerHover, WorkspaceUI.colorDangerHoverLight)
    static let dangerInk = themed(WorkspaceUI.colorDangerInk, WorkspaceUI.colorDangerInkLight)
    static let dangerTint = themed(WorkspaceUI.colorDangerTint, WorkspaceUI.colorDangerTintLight)
    static let focusRing = themed(WorkspaceUI.colorFocusRing, WorkspaceUI.colorFocusRingLight)
    static let idle = themed(WorkspaceUI.colorIdle, WorkspaceUI.colorIdleLight)
}

/// What a status is: picks its tinted background and its dot and text colour.
enum WorkspaceTone {
    case ok, warn, danger, accent, idle
    var ink: Color {
        switch self {
        case .ok: return WorkspacePalette.ok
        case .warn: return WorkspacePalette.warn
        case .danger: return WorkspacePalette.dangerInk
        case .accent: return WorkspacePalette.accentInk
        case .idle: return WorkspacePalette.muted
        }
    }
    var tint: Color {
        switch self {
        case .ok: return WorkspacePalette.okTint
        case .warn: return WorkspacePalette.warnTint
        case .danger: return WorkspacePalette.dangerTint
        case .accent: return WorkspacePalette.accentTint
        case .idle: return WorkspacePalette.well
        }
    }
}

/// The workspace follows the system appearance, the same as the Windows app (0.15). Buttons
/// without a style of their own are secondary buttons.
struct WorkspaceTheme: ViewModifier {
    func body(content: Content) -> some View {
        content
            .background(WorkspacePalette.window)
            .tint(WorkspacePalette.accent)
            .buttonStyle(WorkspaceButtonStyle(.secondary))
    }
}

/// The three buttons of docs/UI_GUIDELINES.md 4: one primary per page, secondary for the rest,
/// stop only for releasing control.
struct WorkspaceButtonStyle: ButtonStyle {
    enum Kind { case primary, secondary, stop }
    let kind: Kind
    init(_ kind: Kind) { self.kind = kind }
    func makeBody(configuration: Configuration) -> some View {
        WorkspaceButton(kind: kind, configuration: configuration)
    }
}

private struct WorkspaceButton: View {
    let kind: WorkspaceButtonStyle.Kind
    let configuration: ButtonStyleConfiguration
    @Environment(\.isEnabled) private var enabled
    @Environment(\.isFocused) private var focused
    @State private var hovering = false

    var body: some View {
        let shape = RoundedRectangle(cornerRadius: WorkspaceUI.radiusControl)
        configuration.label
            .font(.system(size: WorkspaceUI.fontBody))
            .lineLimit(1)
            .padding(.horizontal, 14).frame(minHeight: 30)
            .foregroundStyle(foreground)
            .background(shape.fill(fill))
            .overlay(shape.strokeBorder(border, lineWidth: kind == .secondary ? 1 : 0))
            .overlay(shape.inset(by: -3).stroke(WorkspacePalette.focusRing, lineWidth: 2).opacity(focused ? 1 : 0))
            .opacity(configuration.isPressed ? 0.85 : 1)
            .contentShape(shape)
            .onHover { hovering = $0 }
    }
    private var lit: Bool { enabled && (hovering || configuration.isPressed) }
    private var fill: Color {
        guard enabled else { return WorkspacePalette.well }
        switch kind {
        case .primary: return lit ? WorkspacePalette.accentHover : WorkspacePalette.accent
        case .secondary: return lit ? WorkspacePalette.hover : WorkspacePalette.well
        case .stop: return lit ? WorkspacePalette.dangerHover : WorkspacePalette.danger
        }
    }
    private var foreground: Color {
        guard enabled else { return WorkspacePalette.muted }
        return kind == .secondary ? WorkspacePalette.ink : .white
    }
    private var border: Color { lit ? WorkspacePalette.accentInk : WorkspacePalette.line }
}

/// A tinted capsule with a status dot: the header status, permission summaries, link quality.
struct StatusPill: View {
    let text: String
    let tone: WorkspaceTone
    var body: some View {
        HStack(spacing: 6) {
            Circle().fill(tone.ink).frame(width: 8, height: 8)
            Text(text).font(.caption).foregroundStyle(tone.ink)
        }
        .padding(.horizontal, 10).frame(height: 26)
        .background(Capsule().fill(tone.tint))
    }
}

extension View {
    /// The 2 px keyboard focus outline for custom controls that are not buttons.
    func workspaceFocusRing(_ focused: Bool, cornerRadius: CGFloat = WorkspaceUI.radiusControl) -> some View {
        overlay(
            RoundedRectangle(cornerRadius: cornerRadius).inset(by: -3)
                .stroke(WorkspacePalette.focusRing, lineWidth: 2).opacity(focused ? 1 : 0))
    }
}

/// Progressive-disclosure settings card: a single scannable header row with icon, title,
/// current summary (text or StatusPill) and chevron; detail controls expand on demand.
struct SettingsExpanderCard<Badge: View, Content: View>: View {
    let title: String
    let icon: String
    @Binding var expanded: Bool
    @ViewBuilder let badge: Badge
    @ViewBuilder let content: Content
    @State private var hovering = false

    init(
        _ title: String, icon: String, expanded: Binding<Bool>,
        @ViewBuilder badge: () -> Badge, @ViewBuilder content: () -> Content
    ) {
        self.title = title
        self.icon = icon
        self._expanded = expanded
        self.badge = badge()
        self.content = content()
    }

    var body: some View {
        VStack(alignment: .leading, spacing: 0) {
            Button {
                withAnimation(.easeInOut(duration: 0.16)) { expanded.toggle() }
            } label: {
                HStack(spacing: 10) {
                    Image(systemName: icon)
                        .foregroundStyle(WorkspacePalette.accentInk)
                        .frame(width: 20)
                    Text(title)
                        .font(.headline)
                        .foregroundStyle(WorkspacePalette.ink)
                    Spacer(minLength: 12)
                    badge
                    Image(systemName: expanded ? WorkspaceUI.iconExpanded : WorkspaceUI.iconCollapsed)
                        .font(.caption.weight(.semibold))
                        .foregroundStyle(WorkspacePalette.muted)
                        .frame(width: 14)
                }
                .padding(.horizontal, WorkspaceUI.cardPadding)
                .padding(.vertical, 14)
                .frame(maxWidth: .infinity, alignment: .leading)
                .background(hovering ? WorkspacePalette.hover.opacity(0.6) : .clear)
                .contentShape(Rectangle())
            }
            .buttonStyle(.plain)
            .onHover { hovering = $0 }
            .accessibilityAddTraits(.isHeader)
            .accessibilityValue(expanded ? "已展開" : "已折疊")

            if expanded {
                Divider()
                VStack(alignment: .leading, spacing: 14) { content }
                    .frame(maxWidth: .infinity, alignment: .leading)
                    .padding(WorkspaceUI.cardPadding)
            }
        }
        .background(RoundedRectangle(cornerRadius: WorkspaceUI.radiusCard).fill(WorkspacePalette.card))
        .overlay(RoundedRectangle(cornerRadius: WorkspaceUI.radiusCard).stroke(WorkspacePalette.line))
        .clipShape(RoundedRectangle(cornerRadius: WorkspaceUI.radiusCard))
    }
}

struct SettingsSummaryLabel: View {
    let text: String
    var body: some View {
        Text(text).font(.caption).foregroundStyle(WorkspacePalette.muted).lineLimit(1)
    }
}

extension SettingsExpanderCard where Badge == SettingsSummaryLabel {
    init(
        _ title: String, icon: String, summary: String, expanded: Binding<Bool>,
        @ViewBuilder content: () -> Content
    ) {
        self.init(title, icon: icon, expanded: expanded) {
            SettingsSummaryLabel(text: summary)
        } content: {
            content()
        }
    }
}
