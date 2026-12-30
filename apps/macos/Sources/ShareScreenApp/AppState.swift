import AppKit
import Combine
import ShareScreenFFI
import SwiftUI

func withFFI(_ pointer: UnsafeMutablePointer<CChar>?) -> String {
    guard let pointer else { return "{}" }
    defer { ss_string_free(pointer) }
    return String(cString: pointer)
}

struct DisplaySetJSON: Decodable {
    struct Display: Decodable {
        struct Rect: Decodable {
            struct Size: Decodable {
                let width: Int64
                let height: Int64
            }
            let x: Int64
            let y: Int64
            let size: Size
        }
        struct Scale: Decodable { let scaled: UInt32 }
        let id: String
        let name: String
        let logical: Rect
        let ppi: Scale
    }
    let mac: Display
    let latitude: Display
    let dell: Display?
}

final class AppState: ObservableObject {
    struct Block: Codable, Identifiable, Equatable {
        let id: String
        let name: String
        var x: Int64
        var y: Int64
        let width: Int64
        let height: Int64
        let ppi: UInt32
        let dell: Bool
        var demo: Bool { id.hasPrefix("demo-") }
    }
    struct Arrangement: Codable { let blocks: [Block] }
    let connection = ConnectionStore()
    let arrangement = ArrangementStore()
    let stream = StreamStore()
    let pairingStore = PairingStore()
    private var storeObservers: [AnyCancellable] = []
    @Published var statusToken = "unpaired"
    @Published var statusMessage = "未配對，排列預覽"
    @Published var alertMessage: String?
    var baselineDisplayNames: [String: String] = [:]
    @Published var remoteAddress = ""
    @Published var expectedFingerprint = ""
    var pairing: PairingBridge?
    var pairingTimer: Timer?
    @Published var controlling = false
    @Published var remoteOwnership = false
    @Published var accessibilityGranted = false
    @Published var screenCaptureGranted = false
    @Published var localNetwork = NetworkInventory.empty
    // High-frequency telemetry is sampled by the diagnostics UI. It must not
    // invalidate every view that observes the connection and input owner.
    let telemetry = ObservableObjectPublisher()
    var pointerRoutingStats = PointerRoutingStats()
    @Published var pointerTraceActive = false
    @Published var pointerTraceMessage = ""
    @Published var pointerTraceFile: URL?
    var pointerTraceTimer: Timer?
    var streamPerformance = EncodedFrameGate.Snapshot(
        capturedFPS: 0, sentFPS: 0, droppedFPS: 0, averageEncodeMS: 0)
    var lastNetworkPublication = Date.distantPast
    var lastAdapt = Date.distantPast
    var networkSnapshot: NetworkSnapshot? {
        didSet {
            if oldValue?.local_endpoint != networkSnapshot?.local_endpoint
                || oldValue?.peer_endpoint != networkSnapshot?.peer_endpoint
                || oldValue?.remote != networkSnapshot?.remote
                || (oldValue?.report_age_ms ?? .max <= 15_000) != (networkSnapshot?.report_age_ms ?? .max <= 15_000)
            {
                objectWillChange.send()
            }
        }
    }
    @Published var automaticConnection = false
    @Published var inputMethodShortcut: InputMethodShortcut = .shift
    @Published var invertScroll = false
    @Published var acceleration = false
    @Published var windowsModifiers: WindowsModifierMode = .standard
    @Published var pointerGain = InputTuning.recommended.pointer
    @Published var scrollGain = InputTuning.recommended.scroll
    /// How far Windows's own mouse moves the shared pointer, per raw mouse count.
    @Published var sharedMouseGain = InputTuning.sharedRecommended
    @Published var checkingLink = false
    /// Updating the Windows app from this Mac, while connected.
    var resumeAfterUnlock = false
    /// Set at an unlock that should resume control; cleared once it resumes or gives up.
    var unlockResumeDeadline: Date?
    @Published var resumeAvailable = false
    /// The person chose to resume control by itself after an automatic reconnect.
    @Published var resumeControlAutomatically = false
    /// Windows's own mouse and keyboard drive the pointer while this Mac controls (SharedPointer.swift).
    @Published var sharedPeerInput = true
    var sharedTimer: Timer?
    /// Wakes the main queue when Windows's input arrives. Made once and never closed, so a session
    /// still writing to it can never reach a reused descriptor.
    var sharedWake: (write: Int32, source: DispatchSourceRead)?
    var sharedAnnounced: (onPeer: Bool, at: Date)?
    /// Edge rules that keep the pointer on the Mac (corners, full screen, a held key).
    @Published var edgeCrossing = EdgeCrossingGuard.Settings()
    /// Control or the extended desktop was running when the connection dropped.
    var lastResumeReport: String?
    var resumeAfterDrop = false {
        didSet {
            if oldValue != resumeAfterDrop {
                ConnectionLog.logger.notice(
                    "resumeAfterDrop \(oldValue, privacy: .public) -> \(self.resumeAfterDrop, privacy: .public)")
            }
        }
    }
    @Published var preferredMode = "windows"
    @Published var peerDisplayName = ""
    var resumeAfterWake = false
    var connectionRetries = 0
    var recoveryBlocked = false
    var knownNetwork: NetworkInventory?
    var routeFingerprint: String?
    var networkReadPending = false
    var networkReadCallbacks: [() -> Void] = []
    var lastNetworkRead = Date.distantPast
    var lastProbe = Date.distantPast
    var deniedUntil: [String: Date] = [:]
    var probe: LinkProbeBridge?
    var probeCandidate: LinkCandidate?
    var automaticProbe = false
    var recoveryCandidates: [LinkCandidate] = []
    /// The reconnection race running now (Happy Eyeballs over `recoveryCandidates`).
    var recoveryRace: LinkProbeBridge?
    var recoveryRound: [LinkCandidate] = []
    var recoveryDeadline = Date.distantPast
    var nextAttempt = Date.distantPast
    var recoveryActive = false
    var recoveryAutomatic = false
    var attemptedAddress = ""
    let discovery = DeviceDiscovery()
    var discoveryTimer: Timer?
    var probeFromDiscovery = false
    lazy var localDisplayHostName = Host.current().localizedName ?? ""
    let nativeDisplayProvider: () -> [NativeDisplay]
    var physicalDisplays: [NativeDisplay] {
        nativeDisplayProvider().filter { $0.displayID != displayStream.displayID }
    }
    var diagnosticMacScreens: [Block] { physicalDisplays.map(\.block) }
    var displayBindings: [String: String] = [:]
    var receiverStableID: String?
    let displayStream = DisplayStreamEngine()
    var streamRequest: UInt64?
    var activeStreamID: UInt64? { videoPhase == .active ? streamRequest : nil }
    var streamStarting = false
    var codecFallbacks: [StreamProfile] = []
    var retryLocalEncoder = false
    var startupRetry: StreamStartupRetry?
    var lastCodecFailure: String?
    var startupRetried = false
    var startupBegan: UInt64?
    var startupElapsedMS: UInt64?
    var streamTask: Task<Void, Never>?
    /// Plain-text clipboard sharing with the paired Windows.
    /// This connection already asked the agent to sync clipboard images.
    var imagesRequested = false
    @Published var imageAgreement = false
    @Published var clipboardSync = true
    let hostReceiver = ReceiverState()
    @Published var receiverVisible = false
    /// The person pressed "連線並控制": control starts once connected, if the arrangement and
    /// permission are ready by then. Set only by that button; never by a reconnect.
    var controlAfterConnect: Date?
    /// Who may connect in and control this Mac while it is not controlling another computer.
    @Published var standbyMode = StandbyMode.ask
    @Published var standbyVideo = false
    /// Short notices at the top of the screen and the ring where the pointer lands (0.15).
    @Published var statusHints = true
    /// The menu bar asks the workspace window to show this tab.
    @Published var requestedTab: WorkspaceTab?
    let hud = StatusHUD()
    let ripple = CursorRipple()
    /// An older peer (0.14) opened a clipboard-only connection: control and screens are not offered.
    var peerClipboardOnly: Bool { connectionState == .connected && sessionRoles?.textOnly == true }
    @Published var clipboardSupported = false
    /// Received files and progress, polled with the clipboard.
    @Published var fileQueue = FileQueue()
    @Published var transferNotice = ""
    var clipboard = ClipboardSync()
    /// Copy and paste of files (0.15).
    @Published var paste = PasteState()
    var pendingPaste: PendingPaste?
    /// The Windows copy last seen, and this Mac's clipboard state at that moment.
    var pasteNoted: (transfer: UInt64, change: Int)?
    let pastePanel = PasteProgressPanel()
    var clipboardAnnounced = false
    /// Sends the Mac cursor to a receiver that draws it itself; nil while it is captured into the video.
    var cursorOverlay: CursorOverlaySender?
    @Published var allowWindowsModes = false
    /// The person allowed this device to switch modes; granted again whenever control starts.
    @Published var rememberWorkspaceAccess = false
    var modePointer: ModePointer?
    var resumeWindowsControl = false
    /// The extended desktop stops to take a new quality or receiving screen, then starts again.
    var restartStreamAfterStop = false
    /// The last remote layout put every remote screen where it was saved, matched by stable id.
    var remoteLayoutRestored = false
    lazy var session = SessionBridge(directory: store.directory + "/identity")
    let input = RemoteInputController()
    var controlGeneration: UInt64 = 0
    var statusTimer: Timer?
    var workspaceObservers: [NSObjectProtocol] = []
    var layout = LayoutState(baseline: "{}", working: "{}")
    var store: ConfigStore
    var defaultJSON: String?
    let demoProvider: () -> String

    var arrangementReady: Bool {
        guard connectionState == .connected, !demoMode, !remoteMonitors.isEmpty,
            Set(remoteMonitors.map(\.id)).count == remoteMonitors.count,
            remoteMonitors.allSatisfy({
                (1...32768).contains($0.width) && (1...32768).contains($0.height) && (50...400).contains($0.scale)
            }),
            layout.working == layout.baseline, Self.validationError(layout.baseline) == nil,
            blocks.count <= 8,
            !blocks.contains(where: { $0.demo })
        else { return false }
        let displays = physicalDisplays
        guard blocks.count == remoteMonitors.count + max(1, displays.count),
            displays.allSatisfy({ native in
                blocks.contains {
                    $0.id == native.block.id && $0.width == native.block.width && $0.height == native.block.height
                }
            })
        else { return false }
        return remoteMonitors.allSatisfy { monitor in
            blocks.contains {
                $0.id == monitor.id && $0.width == max(1, monitor.width * 100 / Int64(monitor.scale))
                    && $0.height == max(1, monitor.height * 100 / Int64(monitor.scale))
            }
        }
    }
    var macModeTargetReady: Bool {
        arrangementReady && videoSupported && remoteMonitors.contains { $0.id == receiverMonitor }
    }
    var setupReadiness: SetupReadiness {
        SetupReadiness(
            paired: !expectedFingerprint.isEmpty,
            pairing: pairingPhase.isBusy,
            connection: connectionState, arrangementReady: arrangementReady,
            accessibility: accessibilityGranted, controlling: controlling, videoPhase: videoPhase)
    }
    private var permissionRevision: UInt = 0
    private var permissionCheckPending = false
    func refreshPermissionsInBackground() {
        guard !permissionCheckPending else { return }
        permissionCheckPending = true
        let revision = permissionRevision
        DispatchQueue.global(qos: .utility).async { [weak self] in
            let accessibility = AXIsProcessTrusted()
            let capture = CGPreflightScreenCaptureAccess()
            DispatchQueue.main.async { [weak self] in
                guard let self else { return }
                self.permissionCheckPending = false
                guard revision == self.permissionRevision else { return }
                self.applyPermissions(accessibility, capture)
            }
        }
    }
    func refreshPermissions() {
        permissionRevision &+= 1
        applyPermissions(AXIsProcessTrusted(), CGPreflightScreenCaptureAccess())
    }
    private func applyPermissions(_ accessibility: Bool, _ capture: Bool) {
        if accessibilityGranted != accessibility { accessibilityGranted = accessibility }
        if screenCaptureGranted != capture { screenCaptureGranted = capture }
    }
    func openPermissionSettings(screenCapture: Bool = false) {
        let pane = screenCapture ? "Privacy_ScreenCapture" : "Privacy_Accessibility"
        if let url = URL(string: "x-apple.systempreferences:com.apple.preference.security?\(pane)") {
            NSWorkspace.shared.open(url)
        }
    }

    init(
        store: ConfigStore = ConfigStore(), demoProvider: (() -> String)? = nil,
        nativeDisplayProvider: (() -> [NativeDisplay])? = nil
    ) {
        self.store = store
        // The name the other computer lists for this Mac; sent in Hello.
        _ = (Host.current().localizedName ?? "Mac").withCString { ss_set_display_name($0) }
        self.demoProvider = demoProvider ?? { withFFI(ss_demo_displayset()) }
        self.nativeDisplayProvider = nativeDisplayProvider ?? (demoProvider == nil ? NativeDisplay.read : { [] })
        storeObservers = forwardStoreChanges()
        updateDefault()
        switch store.load() {
        case .missing:
            useDefault()
            restoreInput(InputOptions.newDevice)
        case .corrupt(let reason):
            useDefault()
            alertMessage = "無法讀取設定：\(reason)。已載入預設預覽，原檔未覆寫。"
        case .found(let config):
            displayBindings = config.displayBindings ?? [:]
            displayNames = config.displayNames ?? [:]
            baselineDisplayNames = displayNames
            receiverStableID = config.receiverStableID
            expectedFingerprint = config.pairedPeer ?? ""
            remoteAddress = config.lastAddress ?? ""
            automaticConnection = config.automaticConnection ?? false
            resumeControlAutomatically = config.resumeControlAutomatically ?? false
            sharedPeerInput = config.sharedPeerInput ?? true
            edgeCrossing = config.edgeCrossing ?? EdgeCrossingGuard.Settings()
            input.crossingSettings = edgeCrossing
            inputMethodShortcut = InputMethodShortcut(rawValue: config.inputMethodShortcut ?? "") ?? .shift
            let tuning = InputTuning(pointer: config.pointerGain, scroll: config.scrollGain)
            pointerGain = tuning.pointer
            scrollGain = tuning.scroll
            sharedMouseGain = InputTuning.sharedGain(config.sharedMouseGain)
            input.sharedGain = sharedMouseGain
            preferredMode = config.preferredMode == "mac" ? "mac" : "windows"
            clipboardSync = config.clipboardSync ?? true
            standbyMode = StandbyMode(rawValue: config.standbyMode ?? "") ?? .ask
            standbyVideo = config.standbyVideo ?? false
            statusHints = config.statusHints ?? true
            peerDisplayName = String((config.peerName ?? "").prefix(64))

            deviceProfiles = config.deviceProfiles ?? [:]
            rememberWorkspaceAccess = deviceProfiles[expectedFingerprint]?.workspaceAccess ?? false
            streamProfile = config.streamProfile?.normalized ?? StreamProfile()
            restoreInput(config.inputOptions ?? InputOptions())
            if let saved = config.layout, Self.validationError(saved) == nil {
                layout = LayoutState(baseline: saved, working: saved)
                reloadWorking()
                statusMessage = "已讀取保存的排列，遠端螢幕仍為示範"
            } else if config.layout == nil {
                useDefault()
            } else {
                useDefault()
                alertMessage = "保存的排列無效，已載入預設預覽，原檔未覆寫。"
            }
        }
        discovery.onChange = { [weak self] devices in
            self?.discoveredWindows = devices
            self?.discoveryMessage =
                devices.isEmpty ? "等待對方顯示配對碼或開始共享…" : "已找到 \(devices.count) 台裝置；選擇後輸入配對碼"
        }
        discovery.onError = { [weak self] in self?.discoveryMessage = $0 }
        if automaticConnection { DispatchQueue.main.async { [weak self] in self?.findWindows() } }
        // Peer standby starts with the app (never inside unit tests, which must not bind ports).
        if demoProvider == nil && ProcessInfo.processInfo.environment["XCTestConfigurationFilePath"] == nil {
            DispatchQueue.main.asyncAfter(deadline: .now() + 1) { [weak self] in self?.resumeStandby() }
        }
        for name in [NSWorkspace.willSleepNotification, NSWorkspace.sessionDidResignActiveNotification] {
            workspaceObservers.append(
                NSWorkspace.shared.notificationCenter.addObserver(forName: name, object: nil, queue: .main) {
                    [weak self] _ in
                    self?.prepareForSleep()
                    ss_session_clear_cached_secrets()
                })
        }
        for name in [NSWorkspace.didWakeNotification, NSWorkspace.sessionDidBecomeActiveNotification] {
            workspaceObservers.append(
                NSWorkspace.shared.notificationCenter.addObserver(forName: name, object: nil, queue: .main) {
                    [weak self] _ in self?.resumeAfterSleep()
                })
        }
    }
    func prepareForSleep() {
        let shouldResume =
            automaticConnection && !expectedFingerprint.isEmpty
            && (resumeAfterWake || connectionState == .connected || connectionState == .connecting || recoveryActive)
        let wasActive = controlling || videoPhase == .active
        disconnect()
        resumeAfterWake = shouldResume
        resumeAfterDrop = shouldResume && wasActive
        connectionMessage =
            !shouldResume
            ? "Mac 已睡眠或鎖定，遠端控制已停止；回來後可重新連線"
            : resumeAfterDrop && resumeControlAutomatically
                ? "Mac 已睡眠或鎖定；解鎖後會重新連線並恢復控制" : "Mac 已睡眠或鎖定；回來後會重新尋找裝置，不會自動接管輸入"
    }
    func resumeAfterSleep() {
        guard resumeAfterWake, automaticConnection else { return }
        resumeAfterWake = false
        refreshPermissions()
        refreshNetwork()
        if NetworkEndpoint(remoteAddress) != nil { connect() }
        findWindows()
    }
    var linkOverview: LinkOverview {
        LinkOverview.current(connected: connectionState == .connected, snapshot: networkSnapshot, local: localNetwork)
    }
    var workspaceIssue: WorkspaceIssue? {
        WorkspaceIssue.explain(
            videoPhase == .error ? videoMessage : connectionMessage,
            wireless: !attemptedAddress.hasPrefix("169.254.") && localNetwork.onWiFiOnly)
    }
    /// "有線，2 ms，1080p60 HEVC" while the extended desktop runs, for the connection diagram.
    var liveQuality: String? {
        guard videoPhase == .active, let network = networkSnapshot else { return nil }
        let rtt = (network.rtt_age_ms ?? .max) <= 15_000 ? network.rtt_ms : nil
        return Self.liveQuality(wireless: wirelessRoute, rtt: rtt, profile: displayStream.profile)
    }
    static func liveQuality(wireless: Bool, rtt: Double?, profile: StreamProfile) -> String {
        var parts = [wireless ? "Wi-Fi" : "有線"]
        if let rtt { parts.append(rtt < 1 ? "<1 ms" : "\(Int(rtt.rounded())) ms") }
        parts.append(
            "\(profile.pixelHeight)p\(profile.fps) \(profile.hevc ? (profile.chroma444 == true ? "HEVC 4:4:4" : "HEVC") : "H.264")"
        )
        return parts.joined(separator: "，")
    }
    /// The connected session runs over Wi-Fi on this Mac or on the other computer.
    var wirelessRoute: Bool {
        guard let network = networkSnapshot else { return false }
        return localNetwork.adapter(endpoint: network.local_endpoint)?.kind == "wifi"
            || network.remote?.adapter(endpoint: network.peer_endpoint)?.kind == "wifi"
    }
    func applySpeedPreset(_ preset: SpeedPreset) {
        pointerGain = preset.pointer
        scrollGain = preset.scroll
        updateInputTuning()
    }
    func chooseWindowsMode() {
        preferredMode = "windows"
        saveConnectionSettings()
        stopMacMode()
    }
    func continueWorkspace() {
        if preferredMode == "mac" { startMacMode() } else { startControl() }
    }
    /// One name for the other computer across the UI. Only claims an OS the peer reported.
    var peerName: String { PeerName.label(platform: peerPlatform) }
    var peerVersionMessage: String {
        guard connectionState == .connected, let peer = AppRelease(peerAppVersion) else {
            return "連線時會確認兩台電腦的 ShareScreen 版本相同。"
        }
        return "\(peerName) \(peer.label)：與本機版本相同"
            + (videoSupported ? "" : peerPlatform == "macos" ? "；對方未允許接收畫面" : "")
    }
    deinit {
        statusTimer?.invalidate()
        discoveryTimer?.invalidate()
        pairingTimer?.invalidate()
        discovery.stop()
        pointerTraceTimer?.invalidate()
        for observer in workspaceObservers { NSWorkspace.shared.notificationCenter.removeObserver(observer) }
        input.stop()
        displayStream.stop()
        ss_session_clear_cached_secrets()
    }
}
