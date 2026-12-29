import AppKit
import SwiftUI

/// Window chrome shared by every tab: the sidebar, the toolbar, the role switch,
/// the stage progress and the connection diagram. Layout follows the design canvas
/// "ShareScreen 統一介面設計稿"; the Windows app draws the same structure.

// MARK: - Models (pure, tested)

/// What the line between the two computers says.
enum LinkState: Equatable { case none, waiting, connected, active }

struct ConnectionModel: Equatable {
    var peer: String?
    var peerSystem: String
    var link: LinkState
    var label: String
    var hint: String

    /// This Mac controls another computer.
    static func controller(
        peerName: String, peerPlatform: String?, paired: Bool, pairing: Bool, connection: ConnectionPhase,
        controlling: Bool, address: String, rtt: Double?, peerLocked: Bool = false
    ) -> ConnectionModel {
        let system = peerPlatform.map(PeerName.platformName) ?? ""
        let name = peerName.isEmpty ? (paired ? WorkspaceUI.pairedDevice : nil) : peerName
        let route = address.hasPrefix("169.254.") ? WorkspaceUI.linkWired : WorkspaceUI.linkLan
        let delay = rtt.map { "，往返 \(max(1, Int($0.rounded()))) ms" } ?? ""
        if controlling {
            return .init(
                peer: name, peerSystem: system, link: .active, label: route + delay, hint: WorkspaceUI.linkActiveHint)
        }
        if connection == .connected && peerLocked {
            return .init(
                peer: name, peerSystem: system, link: .connected, label: "對方已鎖定",
                hint: "解鎖後即可控制；剪貼簿照常同步。")
        }
        if connection == .connected {
            return .init(
                peer: name, peerSystem: system, link: .connected, label: route + delay,
                hint: WorkspaceUI.linkConnectedHint)
        }
        if pairing {
            return .init(
                peer: name, peerSystem: system, link: .waiting, label: WorkspaceUI.linkPairing,
                hint: WorkspaceUI.linkPairingHint)
        }
        if connection == .connecting {
            return .init(
                peer: name, peerSystem: system, link: .waiting, label: WorkspaceUI.linkConnecting,
                hint: WorkspaceUI.linkConnectingHint)
        }
        if connection == .updating {
            return .init(
                peer: name, peerSystem: system, link: .waiting, label: "正在更新 Windows",
                hint: "這次連線只用來傳送更新；兩台版本相同後才能控制。")
        }
        return .init(
            peer: name, peerSystem: system, link: .none, label: WorkspaceUI.linkNone,
            hint: name == nil ? WorkspaceUI.linkNoneHint : WorkspaceUI.linkIdleHint)
    }

    /// Another computer controls this Mac.
    static func receiver(phase: String, requester: String, code: String, controlling: Bool = false)
        -> ConnectionModel
    {
        switch phase {
        case "connected":
            return .init(
                peer: requester.isEmpty ? WorkspaceUI.otherComputer : requester, peerSystem: "", link: .active,
                label: controlling ? WorkspaceUI.hostControlling : WorkspaceUI.hostActive,
                hint: "按 Ctrl＋Option＋Escape 立即停止")
        case "idle":
            return .init(
                peer: nil, peerSystem: "", link: .none, label: WorkspaceUI.hostIdle, hint: WorkspaceUI.hostIdleHint)
        default:
            let label = code.isEmpty ? WorkspaceUI.hostWaitPeer : WorkspaceUI.hostWaitCode
            return .init(
                peer: requester.isEmpty ? nil : requester, peerSystem: "", link: .waiting, label: label,
                hint: requester.isEmpty ? WorkspaceUI.hostWaitHint : WorkspaceUI.hostRequestHint)
        }
    }
}

/// The three stages above the diagram; the current one is highlighted.
enum StageProgress {
    enum Mark: Equatable { case done, current, pending }
    static func controller(paired: Bool, connected: Bool, controlling: Bool) -> [(String, Mark)] {
        let at = controlling ? 3 : connected ? 2 : paired ? 1 : 0
        return zip([WorkspaceUI.stagePair, WorkspaceUI.stageConnect, WorkspaceUI.stageControl], 0...).map {
            ($0, $1 < at ? .done : $1 == at ? .current : .pending)
        }
    }
    static func receiver(phase: String, paired: Bool) -> [(String, Mark)] {
        let at = phase == "connected" ? 3 : phase == "idle" ? (paired ? 1 : 0) : (paired ? 1 : 0)
        return zip([WorkspaceUI.stagePair, WorkspaceUI.stageShare, WorkspaceUI.stageControlled], 0...).map {
            ($0, $1 < at ? .done : $1 == at ? .current : .pending)
        }
    }
}

// MARK: - Sidebar

struct WorkspaceSidebar: View {
    @Binding var tab: WorkspaceTab
    static let items: [(WorkspaceTab, String, String)] = [
        (.workspace, WorkspaceUI.home, "house"), (.displays, WorkspaceUI.displays, "display"),
        (.devices, WorkspaceUI.devices, "laptopcomputer.and.iphone"),
        (.settings, WorkspaceUI.settings, "slider.horizontal.3"),
        (.advanced, WorkspaceUI.diagnostics, "checklist"),
    ]
    var body: some View {
        VStack(alignment: .leading, spacing: 2) {
            ForEach(Self.items.indices, id: \.self) { i in
                let (item, title, icon) = Self.items[i]
                let selected = tab == item
                Button {
                    tab = item
                } label: {
                    HStack(spacing: 10) {
                        Image(systemName: icon).frame(width: 18)
                        Text(title)
                        Spacer()
                        Text("⌘\(i + 1)").font(.caption).foregroundStyle(.secondary)
                    }
                    .padding(.horizontal, 10).frame(height: 32)
                    .foregroundStyle(selected ? WorkspacePalette.accentInk : Color.primary)
                    .background(
                        RoundedRectangle(cornerRadius: WorkspaceUI.radiusControl)
                            .fill(selected ? WorkspacePalette.color(WorkspaceUI.colorAccentTint) : .clear)
                    )
                    .contentShape(Rectangle())
                }
                .buttonStyle(.plain)
                .keyboardShortcut(KeyEquivalent(Character(String(i + 1))), modifiers: .command)
                .accessibilityAddTraits(selected ? .isSelected : [])
                .help("\(title)（⌘\(i + 1)）")
            }
            Spacer(minLength: 12)
            Divider()
            HStack(spacing: 10) {
                Image(systemName: "laptopcomputer").frame(width: 32, height: 32)
                    .background(RoundedRectangle(cornerRadius: WorkspaceUI.radiusControl).fill(WorkspacePalette.well))
                VStack(alignment: .leading, spacing: 1) {
                    Text(Host.current().localizedName ?? "這台 Mac").lineLimit(1)
                    Text(WorkspaceUI.thisComputer).font(.caption).foregroundStyle(.secondary)
                }
            }.padding(.horizontal, 6).padding(.top, 8)
        }
        .padding(.horizontal, 10).padding(.vertical, 12)
        .frame(width: 212)
        .frame(maxHeight: .infinity, alignment: .top)
        .background(
            RoundedRectangle(cornerRadius: WorkspaceUI.radiusCard).fill(WorkspacePalette.sidebar)
                .overlay(RoundedRectangle(cornerRadius: WorkspaceUI.radiusCard).stroke(WorkspacePalette.line))
        )
        .accessibilityElement(children: .contain)
        .accessibilityLabel("主要分頁")
    }
}

// MARK: - Toolbar

struct WorkspaceToolbar: View {
    let status: String
    let tone: WorkspacePresentation.Tone
    let stopLabel: String?
    let stop: () -> Void
    let openStatus: () -> Void
    var body: some View {
        HStack(spacing: 12) {
            Button(action: openStatus) {
                HStack(spacing: 8) {
                    Circle().fill(tone.color).frame(width: 8, height: 8)
                    Text(status).font(.caption)
                }.padding(.horizontal, 12).frame(height: 28)
                    .background(RoundedRectangle(cornerRadius: WorkspaceUI.radiusControl).fill(WorkspacePalette.card))
                    .overlay(RoundedRectangle(cornerRadius: WorkspaceUI.radiusControl).stroke(WorkspacePalette.line))
            }
            .buttonStyle(.plain)
            .help(WorkspaceUI.details)
            .accessibilityLabel("\(WorkspaceUI.details)：\(status)")
            Spacer()
            if let stopLabel {
                Button(role: .destructive, action: stop) { Text(stopLabel) }
                    .buttonStyle(.borderedProminent).tint(WorkspacePalette.danger)
                    .help("與 Ctrl＋Option＋Escape 相同")
                    .accessibilityHint("立即釋放所有按鍵並交回本機控制")
            }
        }
        .frame(height: 44)
    }
}

// MARK: - Role switch and stages

struct WorkspaceRoleSwitch: View {
    @ObservedObject var app: AppState
    @ObservedObject var host: ReceiverState
    var body: some View {
        Picker("這台電腦要做什麼", selection: role) {
            Text(WorkspaceUI.controller).tag(false)
            Text(WorkspaceUI.receiver).tag(true)
        }
        .pickerStyle(.segmented).labelsHidden().fixedSize()
        .disabled(host.phase != "idle" || app.controlling)
        .help(app.receiverVisible ? WorkspaceUI.receiverHint : WorkspaceUI.controllerHint)
    }
    private var role: Binding<Bool> {
        Binding(
            get: { app.receiverVisible },
            set: { receive in
                guard receive != app.receiverVisible, host.phase == "idle" else { return }
                app.disconnect()
                if receive { host.prepare(app) }
                app.receiverVisible = receive
            })
    }
}

struct StageRow: View {
    let stages: [(String, StageProgress.Mark)]
    var body: some View {
        HStack(spacing: 14) {
            ForEach(stages.indices, id: \.self) { i in
                let (title, mark) = stages[i]
                HStack(spacing: 6) {
                    ZStack {
                        Circle().fill(fill(mark)).frame(width: 20, height: 20)
                        if mark == .pending { Circle().stroke(WorkspacePalette.line).frame(width: 20, height: 20) }
                        if mark == .done {
                            Image(systemName: "checkmark").font(.system(size: 10, weight: .bold)).foregroundStyle(
                                .white)
                        } else {
                            Text("\(i + 1)").font(.caption).foregroundStyle(
                                mark == .current ? Color.white : Color.secondary)
                        }
                    }
                    Text(title).font(.caption).foregroundStyle(mark == .pending ? Color.secondary : Color.primary)
                }
                .accessibilityElement(children: .ignore)
                .accessibilityLabel("\(title)：\(mark == .done ? "完成" : mark == .current ? "目前步驟" : "待完成")")
            }
        }
    }
    private func fill(_ mark: StageProgress.Mark) -> Color {
        switch mark {
        case .done: return WorkspacePalette.ok
        case .current: return WorkspacePalette.accent
        case .pending: return .clear
        }
    }
}

// MARK: - Connection diagram

struct ConnectionDiagram: View {
    let model: ConnectionModel
    @Environment(\.accessibilityReduceMotion) private var reduceMotion
    @State private var phase: CGFloat = 0

    var body: some View {
        HStack(spacing: 0) {
            device(
                icon: "laptopcomputer", title: Host.current().localizedName ?? "這台 Mac",
                detail: WorkspaceUI.thisComputer
            )
            .frame(width: 180)
            VStack(spacing: 10) {
                Text(model.label).font(.caption).foregroundStyle(.secondary).monospacedDigit()
                link.frame(height: 24)
                Text(model.hint).font(.caption).foregroundStyle(.secondary)
            }.frame(maxWidth: .infinity)
            Group {
                if let peer = model.peer {
                    device(icon: "display", title: peer, detail: model.peerSystem)
                } else {
                    VStack(spacing: 8) {
                        RoundedRectangle(cornerRadius: WorkspaceUI.radiusControl)
                            .strokeBorder(
                                Color.secondary.opacity(0.6), style: StrokeStyle(lineWidth: 1.5, dash: [5, 4])
                            )
                            .frame(width: 72, height: 54)
                        Text(WorkspaceUI.noDevice)
                        Text(WorkspaceUI.noDeviceHint).font(.caption).foregroundStyle(.secondary)
                    }
                }
            }.frame(width: 180)
        }
        .padding(.horizontal, 20).frame(height: 168)
        .background(RoundedRectangle(cornerRadius: WorkspaceUI.radiusCard).fill(WorkspacePalette.hero))
        .overlay(RoundedRectangle(cornerRadius: WorkspaceUI.radiusCard).stroke(WorkspacePalette.line))
        .accessibilityElement(children: .combine)
        .accessibilityLabel("連線圖：\(model.label)。\(model.hint)")
        .onAppear(perform: animate)
        .onChange(of: model.link) { _ in animate() }
    }

    private func device(icon: String, title: String, detail: String) -> some View {
        VStack(spacing: 8) {
            Image(systemName: icon).font(.system(size: 44, weight: .light)).frame(height: 54)
            Text(title).lineLimit(1)
            if !detail.isEmpty { Text(detail).font(.caption).foregroundStyle(.secondary) }
        }
    }

    @ViewBuilder private var link: some View {
        GeometryReader { geo in
            let mid = geo.size.height / 2
            ZStack(alignment: .leading) {
                switch model.link {
                case .none, .waiting:
                    Path { p in
                        p.move(to: CGPoint(x: 0, y: mid))
                        p.addLine(to: CGPoint(x: geo.size.width, y: mid))
                    }
                    .stroke(
                        Color.secondary.opacity(model.link == .none ? 0.35 : 0.7),
                        style: StrokeStyle(lineWidth: 2, dash: [8, 4], dashPhase: model.link == .waiting ? -phase : 0))
                case .connected, .active:
                    Capsule().fill(model.link == .active ? WorkspacePalette.accent : WorkspacePalette.ok)
                        .frame(height: model.link == .active ? 3 : 2).offset(y: 0)
                }
                if model.link == .active {
                    Image(systemName: "cursorarrow").font(.system(size: 12))
                        .foregroundStyle(WorkspacePalette.accentInk)
                        .frame(width: 24, height: 24)
                        .background(Circle().fill(WorkspacePalette.card))
                        .overlay(Circle().stroke(WorkspacePalette.line))
                        .offset(x: reduceMotion ? geo.size.width / 2 - 12 : (geo.size.width - 24) * (phase / 24))
                }
            }.frame(height: geo.size.height)
        }
    }

    private func animate() {
        phase = 0
        guard !reduceMotion, model.link == .waiting || model.link == .active else { return }
        let duration = model.link == .waiting ? 1.0 : 2.4
        withAnimation(.linear(duration: duration).repeatForever(autoreverses: model.link == .active)) { phase = 24 }
    }
}

extension WorkspacePalette {
    static let sidebar = color(WorkspaceUI.colorSidebar)
    static let hero = color(WorkspaceUI.colorHero)
    static let well = color(WorkspaceUI.colorWell)
    static let ok = color(WorkspaceUI.colorOk)
    static let danger = color(WorkspaceUI.colorDanger)
}

/// Page title with an optional action on the right, the same on every tab.
struct PageTitle<Action: View>: View {
    let title: String
    let action: Action
    init(_ title: String, @ViewBuilder action: () -> Action) {
        self.title = title
        self.action = action()
    }
    var body: some View {
        HStack(spacing: 16) {
            Text(title).font(.system(size: WorkspaceUI.fontTitle, weight: .semibold))
                .accessibilityAddTraits(.isHeader)
            Spacer()
            action
        }
    }
}
