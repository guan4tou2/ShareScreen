import AppKit
import SwiftUI

enum WindowsModifierMode: String, CaseIterable {
    case standard = "⌘ 當 Win，Control 當 Ctrl"
    case swapped = "⌘ 當 Ctrl，Control 當 Win"
    case shared = "⌘ 和 Control 都當 Ctrl，右 Option 當 Win"
}

struct InputOptions: Codable, Equatable {
    var invert = false, accelerate = false, swap = false
    // Optional for profiles written before the shared mode was introduced.
    var sharedControl: Bool?
    /// What a computer paired from 0.15 on starts with: both ⌘C and Control-C copy on Windows.
    /// Saved settings keep what they had.
    static let newDevice = InputOptions(sharedControl: true)
    var modifierMode: WindowsModifierMode {
        sharedControl == true ? .shared : (swap ? .swapped : .standard)
    }

    func mapped(_ code: UInt16) -> UInt16 {
        if sharedControl == true {
            switch code {
            case 54: return 62
            case 55: return 59
            case 61: return 54
            default: return code
            }
        }
        guard swap else { return code }
        switch code {
        case 54: return 62
        case 55: return 59
        case 59: return 55
        case 62: return 54
        default: return code
        }
    }
    /// A key of Windows's own keyboard typing on this Mac (shared pointer): when Command does
    /// Ctrl's work on Windows, Windows's Ctrl does Command's work here, and Windows's Win key Control's.
    func macKey(fromWindows code: UInt16) -> UInt16 {
        guard modifierMode != .standard else { return code }
        switch code {
        case 59: return 55
        case 62: return 54
        case 55: return 59
        case 54: return 62
        default: return code
        }
    }
    // Multiple physical modifiers can own one virtual key. Only the first press
    // and final release should reach Windows.
    func modifierChange(_ code: UInt16, flags: CGEventFlags, held: inout Set<UInt16>) -> (vk: UInt32, down: Bool)? {
        guard let flag = KeyMapping.modifierFlag(code), let vk = KeyMapping.virtualKey(mapped(code)) else { return nil }
        let down = flags.contains(flag) && !held.contains(code)
        if down {
            held.insert(code)
        } else if held.remove(code) == nil {
            return nil
        }
        guard !held.contains(where: { $0 != code && mapped($0) == mapped(code) }) else { return nil }
        return (vk, down)
    }

    func motion(_ gain: Double, dx: Int64, dy: Int64) -> Double {
        guard accelerate else { return gain }
        return gain * (1 + min(0.75, max(0, hypot(Double(dx), Double(dy)) - 4) / 32))
    }
}
struct DeviceProfile: Codable, Equatable {
    var name, address, shortcut, mode: String
    var pointer, scroll: Double
    var options: InputOptions
    var stream: StreamProfile
    var clipboard, only: Bool
    var layout, receiver: String?
    var bindings, names: [String: String]
    /// Grant this device mode switching and arrangement proposals each time control starts.
    var workspaceAccess: Bool? = nil
}
extension AppState {
    var inputOptions: InputOptions {
        InputOptions(
            invert: invertScroll, accelerate: acceleration, swap: windowsModifiers == .swapped,
            sharedControl: windowsModifiers == .shared ? true : nil)
    }
    func restoreInput(_ options: InputOptions) {
        invertScroll = options.invert
        acceleration = options.accelerate
        windowsModifiers = options.modifierMode
    }
    var currentProfile: DeviceProfile {
        DeviceProfile(
            name: String(peerDisplayName.prefix(64)), address: remoteAddress, shortcut: inputMethodShortcut.rawValue,
            mode: preferredMode, pointer: pointerGain, scroll: scrollGain, options: inputOptions,
            stream: streamProfile.normalized, clipboard: clipboardSync, only: false, layout: nil,
            receiver: receiverStableID, bindings: displayBindings, names: baselineDisplayNames,
            workspaceAccess: rememberWorkspaceAccess ? true : nil)
    }
    /// Another paired device, also while connected: the current session ends the usual way
    /// (input released, extended desktop stopped), then the new device connects and control
    /// starts as with "連線並控制".
    func switchDevice(_ id: String) {
        guard id != expectedFingerprint, deviceProfiles[id] != nil, !receiverVisible,
            layout.working == layout.baseline, !pairingPhase.isBusy
        else { return }
        let reconnect = connectionState != .disconnected
        if reconnect { disconnect() }
        selectProfile(id)
        if reconnect { connectAndControl() }
    }
    func selectProfile(_ id: String, pairedNow: Bool = false) {
        guard id.count == 64, id != expectedFingerprint else { return }
        let address = remoteAddress
        if expectedFingerprint.count == 64, deviceProfiles[expectedFingerprint] == nil {
            var previous = currentProfile
            if case .found(let old) = store.load() {
                previous.address = old.lastAddress ?? ""
                previous.layout = old.layout
            }
            deviceProfiles[expectedFingerprint] = previous
        }
        let saved = deviceProfiles[id]
        guard pairedNow || saved != nil else { return }
        expectedFingerprint = id
        peerDisplayName = saved?.name ?? ""
        remoteAddress = pairedNow ? address : saved?.address ?? ""
        let tuning = InputTuning(pointer: saved?.pointer, scroll: saved?.scroll)
        pointerGain = tuning.pointer
        scrollGain = tuning.scroll
        restoreInput(saved?.options ?? InputOptions.newDevice)
        inputMethodShortcut = InputMethodShortcut(rawValue: saved?.shortcut ?? "") ?? .shift
        streamProfile = saved?.stream.normalized ?? StreamProfile()
        clipboardSync = saved?.clipboard ?? false
        rememberWorkspaceAccess = saved?.workspaceAccess ?? false
        preferredMode = saved?.mode ?? "windows"
        receiverMonitor = ""
        receiverStableID = saved?.receiver
        displayBindings = saved?.bindings ?? [:]
        displayNames = saved?.names ?? [:]
        baselineDisplayNames = displayNames
        demoMode = true
        if let json = saved?.layout, Self.validationError(json) == nil {
            layout = LayoutState(baseline: json, working: json)
            reloadWorking()
        } else {
            useDefault()
        }
        saveConnectionSettings(switching: true)
    }
}

struct DevicesTab: View {
    @ObservedObject var app: AppState
    @ObservedObject var host: ReceiverState
    let pair: () -> Void
    @State private var forgetting: String?
    var body: some View {
        VStack(alignment: .leading, spacing: 14) {
            PageTitle(WorkspaceUI.devices) {
                HStack {
                    Button(WorkspaceUI.showCode) {
                        // Standby pauses while this Mac shows a code and resumes afterwards.
                        if host.standby { host.stop() }
                        host.prepare(app)
                        host.begin(app, pair: true)
                    }.disabled(!available || !host.free)
                    Button(WorkspaceUI.enterCode, action: pair).buttonStyle(WorkspaceButtonStyle(.primary))
                        .disabled(!available || !host.free)
                }
            }
            Hint("在一台顯示配對碼，另一台輸入").help("任一台電腦都可以顯示配對碼，在另一台輸入。配對後兩台互相信任，連線時再選擇由哪一台控制。")
            if host.phase == "offering" {
                DashboardCard {
                    HStack {
                        Text("這台 Mac 的配對碼").font(.headline)
                        Spacer()
                        Button(WorkspaceUI.cancelPairing) {
                            host.stop()
                            app.resumeStandby()
                        }
                    }
                    Text("本機位址  " + host.address).textSelection(.enabled)
                    PairingCodeView(host: host)
                    if !host.message.isEmpty { Text(host.message) }
                }
            } else if host.phase == "idle" && !host.message.isEmpty {
                Hint(host.message)
            }
            Text("已配對的電腦").font(.headline)
            if !switchable {
                Hint("請先套用或取消排列，並結束這台 Mac 正在接受的控制，再切換裝置。")
            } else if !available {
                Hint("配對前請先中斷連線；切換裝置會自動中斷目前的連線。")
            }
            if ids.isEmpty { Hint("還沒有配對裝置。按「顯示配對碼」或「輸入對方的配對碼」開始。") }
            ForEach(ids, id: \.self) { id in
                let current = id == app.expectedFingerprint
                let profile = current ? app.currentProfile : app.deviceProfiles[id]
                if let profile {
                    HStack(spacing: 12) {
                        Image(systemName: "desktopcomputer")
                            .font(.title2)
                            .foregroundStyle(current ? WorkspacePalette.accentInk : WorkspacePalette.muted)
                            .frame(width: 36, height: 36)
                            .background(
                                RoundedRectangle(cornerRadius: WorkspaceUI.radiusControl)
                                    .fill(current ? WorkspacePalette.accentTint : WorkspacePalette.well)
                            )
                            .accessibilityHidden(true)
                        VStack(alignment: .leading, spacing: 2) {
                            Text(name(profile, id)).fontWeight(.semibold)
                            Text(details(profile)).font(.caption).foregroundStyle(WorkspacePalette.muted)
                        }
                        Spacer()
                        if current {
                            StatusPill(text: "使用中", tone: .accent)
                        } else {
                            Button(app.connectionState == .disconnected ? "選取" : "切換並連線") {
                                app.switchDevice(id)
                            }.disabled(!switchable)
                        }
                        Button(WorkspaceUI.removeDevice, role: .destructive) { forgetting = id }
                            .disabled(!host.free)
                            .accessibilityLabel(WorkspaceUI.removeDevice + " " + name(profile, id))
                    }
                    .padding(14)
                    .background(
                        RoundedRectangle(cornerRadius: WorkspaceUI.radiusCard)
                            .fill(WorkspacePalette.card)
                    )
                    .overlay(
                        RoundedRectangle(cornerRadius: WorkspaceUI.radiusCard)
                            .stroke(
                                current ? WorkspacePalette.accent : WorkspacePalette.line, lineWidth: current ? 1.5 : 1)
                    )
                }
            }
            Hint("每次連線一台").help("每次連線一台。選取後回首頁連線，將以配對身分檢查對方。")
        }
        .confirmationDialog(
            "移除這台電腦？", isPresented: Binding(get: { forgetting != nil }, set: { if !$0 { forgetting = nil } }),
            titleVisibility: .visible
        ) {
            Button(WorkspaceUI.removeDevice, role: .destructive) {
                if let id = forgetting { app.forgetDevice(id) }
                forgetting = nil
            }
            Button("取消", role: .cancel) { forgetting = nil }
        } message: {
            Text("這台 Mac 會立即停止信任它；若正連線到它，會先中斷連線。之後需要重新配對才能連線。")
        }
    }
    private func name(_ profile: DeviceProfile, _ id: String) -> String {
        profile.name.isEmpty ? "電腦 " + String(id.prefix(8)) : profile.name
    }
    private func details(_ profile: DeviceProfile) -> String {
        (profile.address.isEmpty ? "位址由自動尋找決定" : profile.address) + "，" + profile.stream.choiceLabel
    }
    /// Switching disconnects first, so only an unsaved arrangement, this Mac being controlled
    /// or pairing in progress hold it back.
    private var switchable: Bool {
        !app.receiverVisible && app.layout.working == app.layout.baseline && !app.pairingPhase.isBusy
    }
    private var available: Bool {
        !app.receiverVisible && app.connectionState == .disconnected && app.layout.working == app.layout.baseline
            && !app.pairingPhase.isBusy
    }
    private var ids: [String] {
        Set(Array(app.deviceProfiles.keys) + [app.expectedFingerprint]).filter { $0.count == 64 }.sorted()
    }
}

@MainActor
func identifyScreens() {
    for (index, screen) in NSScreen.screens.enumerated() {
        let frame = screen.visibleFrame
        let panel = NSPanel(
            contentRect: NSRect(x: frame.midX - 190, y: frame.midY - 58, width: 380, height: 116),
            styleMask: [.borderless, .nonactivatingPanel], backing: .buffered, defer: false)
        panel.isReleasedWhenClosed = false
        panel.backgroundColor = NSColor.black.withAlphaComponent(0.84)
        panel.ignoresMouseEvents = true
        panel.level = .floating
        panel.collectionBehavior = [.canJoinAllSpaces, .fullScreenAuxiliary]
        panel.contentView = NSHostingView(
            rootView: VStack {
                Text(String(index + 1)).font(.system(size: 48, weight: .bold))
                Text(screen.localizedName).font(.title2).lineLimit(1)
            }.foregroundStyle(.white).frame(width: 380, height: 116))
        panel.orderFrontRegardless()
        DispatchQueue.main.asyncAfter(deadline: .now() + 2) { panel.close() }
    }
}

extension LinkCandidate {
    /// The path that just failed goes last, unless it is a direct link that is still ready here:
    /// then the drop was most likely a stall, and the cable is the fastest way back. Paths this Mac
    /// can likely reach come before the rest.
    static func retryOrder(
        _ paths: [Self], failed: String, denied: [String: Date], local: NetworkInventory = .empty, now: Date = Date()
    ) -> [Self] {
        var seen = Set<String>()
        let unique = paths.filter { seen.insert($0.address).inserted }
        let failedPath = unique.filter { $0.address == failed }
        let cableFirst =
            NetworkEndpoint(failed)?.host.hasPrefix("169.254.") == true && local.directLinkReady ? failedPath : []
        let usable = unique.filter { $0.address != failed && denied[$0.address, default: .distantPast] <= now }
        let reachable = usable.filter { local.likelyReachable($0.address) }
        let rest = usable.filter { !local.likelyReachable($0.address) }
        return cableFirst + reachable + rest + (cableFirst.isEmpty ? failedPath : [])
    }
}

extension LinkCandidate {
    /// A cable path: wired adapters, or an IPv4 link-local address (direct USB4/Thunderbolt link).
    var wired: Bool { priority == 0 || address.hasPrefix("169.254.") }
    /// One reconnection round races each distinct address once, in list order, up to 8.
    static func raceRound(_ candidates: [Self]) -> [Self] {
        var seen = Set<String>()
        return Array(candidates.filter { seen.insert($0.address).inserted }.prefix(8))
    }
    /// The list after a round: the first entry of each raced address is used up; repeats stay
    /// for later rounds.
    static func afterRound(_ candidates: [Self], raced: [Self]) -> [Self] {
        var left = Set(raced.map(\.address))
        return candidates.filter { !left.contains($0.address) || left.remove($0.address) == nil }
    }
    /// The JSON `ss_link_race_start` reads.
    static func raceJSON(_ round: [Self]) -> String {
        let items = round.map { ["address": $0.address, "wired": $0.wired] as [String: Any] }
        guard let data = try? JSONSerialization.data(withJSONObject: items) else { return "[]" }
        return String(decoding: data, as: UTF8.self)
    }
}

extension AppState {
    /// The name a peer reported in Hello, used only while this device has no name yet: a name the
    /// person typed or one from discovery and pairing stays.
    static func adoptedName(current: String, reported: String?) -> String? {
        guard current.isEmpty, let reported, !reported.isEmpty else { return nil }
        return String(reported.prefix(64))
    }
}
