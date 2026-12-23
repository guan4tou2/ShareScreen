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
            stream: streamProfile.normalized, clipboard: clipboardSync, only: clipboardOnly, layout: nil,
            receiver: receiverStableID, bindings: displayBindings, names: baselineDisplayNames,
            workspaceAccess: rememberWorkspaceAccess ? true : nil)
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
        restoreInput(saved?.options ?? InputOptions())
        inputMethodShortcut = InputMethodShortcut(rawValue: saved?.shortcut ?? "") ?? .shift
        streamProfile = saved?.stream.normalized ?? StreamProfile()
        clipboardSync = saved?.clipboard ?? false
        clipboardOnly = saved?.only ?? false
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
    let pair: () -> Void
    var body: some View {
        VStack(alignment: .leading, spacing: 14) {
            PageTitle(WorkspaceUI.devices) {
                Button("配對新的裝置", action: pair).buttonStyle(.borderedProminent).disabled(!available)
            }
            Text("已配對的電腦").font(.headline)
            if !available { Hint("請先停止共享、中斷連線並套用或取消排列，再切換裝置。") }
            if ids.isEmpty { Hint("還沒有配對裝置。請先在對方電腦開啟共享。") }
            ForEach(ids, id: \.self) { id in
                let current = id == app.expectedFingerprint
                let profile = current ? app.currentProfile : app.deviceProfiles[id]
                if let profile {
                    GroupBox {
                        HStack {
                            Image(systemName: "desktopcomputer").font(.title2)
                            VStack(alignment: .leading) {
                                Text(profile.name.isEmpty ? "電腦 " + String(id.prefix(8)) : profile.name).bold()
                                Text(profile.address + "，" + profile.stream.label).foregroundStyle(.secondary)
                            }
                            Spacer()
                            if current {
                                Text("使用中").foregroundStyle(Color.accentColor)
                            } else {
                                Button("選取") { app.selectProfile(id) }.disabled(!available)
                            }
                        }.padding(8)
                    }
                }
            }
            Hint("每次連線一台。選取後回首頁連線，將以配對身分檢查對方。")
        }
    }
    private var available: Bool {
        !app.receiverVisible && app.connectionState == "disconnected" && app.layout.working == app.layout.baseline
            && app.pairingPhase != "waiting"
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
