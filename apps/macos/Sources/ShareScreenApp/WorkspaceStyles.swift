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
    /// One dark palette, the same as Windows: the colours do not follow the system appearance.
    static func solid(_ rgb: Int) -> Color {
        Color(nsColor(rgb))
    }
    static let window = solid(WorkspaceUI.colorWindow)
    static let sidebar = solid(WorkspaceUI.colorSidebar)
    static let card = solid(WorkspaceUI.colorCard)
    static let hero = solid(WorkspaceUI.colorHero)
    static let well = solid(WorkspaceUI.colorWell)
    static let hover = solid(WorkspaceUI.colorHover)
    static let line = solid(WorkspaceUI.colorLine)
    static let ink = solid(WorkspaceUI.colorInk)
    static let muted = solid(WorkspaceUI.colorMuted)
    static let accent = solid(WorkspaceUI.colorAccent)
    static let accentHover = solid(WorkspaceUI.colorAccentHover)
    static let accentInk = solid(WorkspaceUI.colorAccentInk)
    static let accentTint = solid(WorkspaceUI.colorAccentTint)
    static let ok = solid(WorkspaceUI.colorOk)
    static let okTint = solid(WorkspaceUI.colorOkTint)
    static let warn = solid(WorkspaceUI.colorWarn)
    static let warnTint = solid(WorkspaceUI.colorWarnTint)
    static let danger = solid(WorkspaceUI.colorDanger)
    static let dangerHover = solid(WorkspaceUI.colorDangerHover)
    static let dangerInk = solid(WorkspaceUI.colorDangerInk)
    static let dangerTint = solid(WorkspaceUI.colorDangerTint)
    static let focusRing = solid(WorkspaceUI.colorFocusRing)
    static let idle = solid(WorkspaceUI.colorIdle)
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

/// Unified dark workspace appearance shared with Windows; locks native macOS controls to dark
/// so system pickers, text fields, and alerts match the fixed dark palette.
struct WorkspaceTheme: ViewModifier {
    func body(content: Content) -> some View {
        content
            .background(WorkspacePalette.window)
            .tint(WorkspacePalette.accent)
            .buttonStyle(WorkspaceButtonStyle(.secondary))
            .preferredColorScheme(.dark)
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
                    SectionIcon(icon)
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

/// A labelled drop-down in the workspace colours: as wide as its choice, on the well colour with
/// a line border, the same as a text field. The native menu picker stretched across the card in
/// system grey (2026-12-31 Mac run). The open menu is still the system's, with a checkmark.
struct WorkspaceMenuPicker<Value: Hashable>: View {
    let title: String
    @Binding var selection: Value
    let options: [(Value, String)]
    @Environment(\.isEnabled) private var enabled

    init(_ title: String, selection: Binding<Value>, options: [(Value, String)]) {
        self.title = title
        self._selection = selection
        self.options = options
    }

    private var current: String {
        options.first(where: { $0.0 == selection })?.1 ?? ""
    }

    var body: some View {
        HStack(spacing: 10) {
            Text(title)
            Menu {
                Picker(title, selection: $selection) {
                    ForEach(options.indices, id: \.self) { index in
                        Text(options[index].1).tag(options[index].0)
                    }
                }
                .pickerStyle(.inline)
                .labelsHidden()
            } label: {
                Text(current).font(.system(size: WorkspaceUI.fontBody, weight: .regular))
            }
            .menuStyle(.borderlessButton)
            // A borderless menu draws its title in the tint: keep it in the text colour.
            .tint(WorkspacePalette.ink)
            .foregroundStyle(WorkspacePalette.ink)
            .fixedSize()
            .padding(.horizontal, 10)
            .padding(.vertical, 5)
            .background(WorkspacePalette.well, in: RoundedRectangle(cornerRadius: WorkspaceUI.radiusControl))
            .overlay(RoundedRectangle(cornerRadius: WorkspaceUI.radiusControl).stroke(WorkspacePalette.line))
            .opacity(enabled ? 1 : 0.5)
            .accessibilityLabel(title)
            .accessibilityValue(current)
        }
    }
}
