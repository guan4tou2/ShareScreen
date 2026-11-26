import AppKit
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
    @Published var statusToken = "unpaired"
    @Published var statusMessage = "未配對 · 排列預覽"
    @Published var alertMessage: String?
    @Published var blocks: [Block] = []
    @Published private(set) var displayNames: [String: String] = [:]
    private var baselineDisplayNames: [String: String] = [:]
    @Published var inlineError: String?
    @Published var demoMode = true
    @Published var savedAtText: String?
    @Published var remoteAddress = ""
    @Published var peerCertificate = ""
    @Published var expectedFingerprint = ""
    @Published var ownFingerprint = ""
    @Published var ownCertificatePath = ""
    @Published var pairingCode = ""
    @Published var pairingPhase = "idle"
    @Published var pairingMessage = "在 Windows 顯示一次性配對碼，再於這裡輸入。只需配對一次。"
    private var pairing: PairingBridge?
    private var pairingTimer: Timer?
    @Published var connectionState = "disconnected"
    @Published var connectionMessage = "尚未連線"
    @Published var remoteMonitors: [RemoteMonitor] = []
    @Published var controlling = false
    @Published var remoteOwnership = false
    @Published var accessibilityGranted = false
    @Published var screenCaptureGranted = false
    @Published var videoSupported = false
    @Published var videoPhase = "off"
    @Published var videoMessage = "Windows 模式"
    @Published var receiverMonitor = ""
    @Published var localNetwork = NetworkInventory.empty
    @Published var pointerRoutingStats = PointerRoutingStats()
    @Published var pointerTraceActive = false
    @Published var pointerTraceMessage = ""
    @Published var pointerTraceFile: URL?
    private var pointerTraceTimer: Timer?
    @Published var streamPerformance = EncodedFrameGate.Snapshot(
        capturedFPS: 0, sentFPS: 0, droppedFPS: 0, averageEncodeMS: 0)
    private var lastNetworkPublication = Date.distantPast
    @Published var networkSnapshot: NetworkSnapshot?
    @Published var automaticConnection = false
    @Published var inputMethodShortcut: InputMethodShortcut = .shift
    @Published var pointerGain = InputTuning.recommended.pointer
    @Published var scrollGain = InputTuning.recommended.scroll
    @Published var linkMessage = "首次請手動輸入 Windows 位址並配對"
    @Published var checkingLink = false
    @Published var hardwareReport = HardwareReport()
    @Published var checkingHardware = false
    @Published var peerAppVersion: String?
    @Published var resumeAvailable = false
    @Published var preferredMode = "windows"
    @Published var peerDisplayName = ""
    private var resumeAfterWake = false
    private var connectionRetries = 0
    private var recoveryBlocked = false
    private var knownNetwork: NetworkInventory?
    private var routeFingerprint: String?
    private var lastNetworkRead = Date.distantPast
    private var lastProbe = Date.distantPast
    private var deniedUntil: [String: Date] = [:]
    private var probe: LinkProbeBridge?
    private var probeCandidate: LinkCandidate?
    private var automaticProbe = false
    private var recoveryCandidates: [LinkCandidate] = []
    private var recoveryDeadline = Date.distantPast
    private var nextAttempt = Date.distantPast
    private var recoveryActive = false
    private var recoveryAutomatic = false
    private var attemptedAddress = ""
    @Published var discoveredWindows: [DiscoveredWindows] = []
    @Published var discoveryMessage = "可尋找區網中的 Windows；廣播資料仍需配對驗證"
    private let discovery = DeviceDiscovery()
    private var discoveryTimer: Timer?
    private var probeFromDiscovery = false
    private let nativeDisplayProvider: () -> [NativeDisplay]
    private var physicalDisplays: [NativeDisplay] {
        nativeDisplayProvider().filter { $0.displayID != displayStream.displayID }
    }
    var diagnosticMacScreens: [Block] { physicalDisplays.map(\.block) }
    private var displayBindings: [String: String] = [:]
    private var receiverStableID: String?
    private let displayStream = DisplayStreamEngine()
    private var streamRequest: UInt64?
    var activeStreamID: UInt64? { videoPhase == "active" ? streamRequest : nil }
    private var streamStarting = false
    private var resumeWindowsControl = false
    private lazy var session = SessionBridge(directory: store.directory + "/identity")
    private let input = RemoteInputController()
    private var controlGeneration: UInt64 = 0
    private var statusTimer: Timer?
    private var workspaceObservers: [NSObjectProtocol] = []
    var layout = LayoutState(baseline: "{}", working: "{}")
    var store: ConfigStore
    private var defaultJSON: String?
    private let demoProvider: () -> String

    var arrangementReady: Bool {
        guard connectionState == "connected", !demoMode, !remoteMonitors.isEmpty,
            Set(remoteMonitors.map(\.id)).count == remoteMonitors.count,
            remoteMonitors.allSatisfy({
                (1...32768).contains($0.width) && (1...32768).contains($0.height) && (50...400).contains($0.scale)
            }),
            layout.working == layout.baseline, Self.validationError(layout.baseline) == nil,
            blocks.count == remoteMonitors.count + max(1, physicalDisplays.count), blocks.count <= 8,
            !blocks.contains(where: { $0.demo })
        else { return false }
        guard
            physicalDisplays.allSatisfy({ native in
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
            pairing: ["connecting", "waiting_approval"].contains(pairingPhase),
            connection: connectionState, arrangementReady: arrangementReady,
            accessibility: accessibilityGranted, controlling: controlling, videoPhase: videoPhase)
    }
    func refreshPermissions() {
        let accessibility = AXIsProcessTrusted()
        let capture = CGPreflightScreenCaptureAccess()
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
        self.demoProvider = demoProvider ?? { withFFI(ss_demo_displayset()) }
        self.nativeDisplayProvider = nativeDisplayProvider ?? (demoProvider == nil ? NativeDisplay.read : { [] })
        updateDefault()
        switch store.load() {
        case .missing:
            useDefault()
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
            inputMethodShortcut = InputMethodShortcut(rawValue: config.inputMethodShortcut ?? "") ?? .shift
            let tuning = InputTuning(pointer: config.pointerGain, scroll: config.scrollGain)
            pointerGain = tuning.pointer
            scrollGain = tuning.scroll
            preferredMode = config.preferredMode == "mac" ? "mac" : "windows"
            peerDisplayName = String((config.peerName ?? "").prefix(64))

            if let saved = config.layout, Self.validationError(saved) == nil {
                layout = LayoutState(baseline: saved, working: saved)
                reloadWorking()
                statusMessage = "已讀取保存的排列 · 遠端螢幕仍為示範"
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
                devices.isEmpty ? "等待 Windows 顯示配對碼或啟動共享…" : "已找到 \(devices.count) 台 Windows；選擇後輸入配對碼"
        }
        discovery.onError = { [weak self] in self?.discoveryMessage = $0 }
        if automaticConnection { DispatchQueue.main.async { [weak self] in self?.findWindows() } }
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
            && (resumeAfterWake || connectionState == "connected" || connectionState == "connecting" || recoveryActive)
        disconnect()
        resumeAfterWake = shouldResume
        connectionMessage = shouldResume ? "Mac 已睡眠或鎖定；回來後會重新尋找 Windows，不會自動接管輸入" : "Mac 已睡眠或鎖定，遠端控制已停止；回來後可重新連線"
    }
    func resumeAfterSleep() {
        guard resumeAfterWake, automaticConnection else { return }
        resumeAfterWake = false
        refreshPermissions()
        refreshNetwork()
        if NetworkEndpoint(remoteAddress) != nil { connect() }
        findWindows()
    }
    func refreshHardware() {
        guard !checkingHardware else { return }
        checkingHardware = true
        DispatchQueue.global(qos: .utility).async { [weak self] in
            let report = HardwareReader.read()
            DispatchQueue.main.async {
                self?.hardwareReport = report
                self?.checkingHardware = false
            }
        }
    }
    var linkOverview: LinkOverview {
        LinkOverview.current(connected: connectionState == "connected", snapshot: networkSnapshot, local: localNetwork)
    }
    var workspaceIssue: WorkspaceIssue? {
        WorkspaceIssue.explain(videoPhase == "error" ? videoMessage : connectionMessage)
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
    var peerVersionMessage: String {
        guard connectionState == "connected" else { return "連線後檢查 Windows 版本與功能；不要求無關的更新。" }
        guard let peer = AppRelease(peerAppVersion), peer != AppRelease("0.1.0") else {
            return "Windows 未提供可辨識的發行版本；目前依實際支援功能連線，不強制更新。"
        }
        return "Windows \(peer.label) · 已通過通訊相容性檢查" + (videoSupported ? "" : "；延伸桌面需更新 Windows")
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

    private func updateDefault() {
        struct Reply: Decodable {
            let ok: Bool
            let demo: Bool
            let display_set: DisplaySetJSON
        }
        guard let data = demoProvider().data(using: .utf8),
            let reply = try? JSONDecoder().decode(Reply.self, from: data), reply.ok, reply.demo
        else {
            statusMessage = "無法讀取本機顯示器；可重新偵測"
            return
        }
        func make(_ display: DisplaySetJSON.Display, dell: Bool) -> Block {
            Block(
                id: display.id, name: display.name, x: display.logical.x, y: display.logical.y,
                width: display.logical.size.width, height: display.logical.size.height,
                ppi: display.ppi.scaled, dell: dell)
        }
        var list = [make(reply.display_set.mac, dell: false), make(reply.display_set.latitude, dell: false)]
        if let dell = reply.display_set.dell { list.append(make(dell, dell: true)) }
        let native = physicalDisplays
        if !native.isEmpty {
            list = native.map(\.block)
            if let right = list.max(by: { $0.x + $0.width < $1.x + $1.width }) {
                let demos =
                    [make(reply.display_set.latitude, dell: false)]
                    + (reply.display_set.dell.map { [make($0, dell: true)] } ?? [])
                var nextX = right.x + right.width
                for var demo in demos.prefix(max(0, 8 - list.count)) {
                    demo.x = nextX
                    demo.y = right.y
                    list.append(demo)
                    nextX += demo.width
                }
            }
        }
        if let data = try? JSONEncoder().encode(Arrangement(blocks: list)),
            let json = String(data: data, encoding: .utf8), Self.validationError(json) == nil
        {
            defaultJSON = json
        }
    }

    private func useDefault() {
        guard let json = defaultJSON else {
            inlineError = "未取得可用排列，請重新偵測"
            return
        }
        layout = LayoutState(baseline: json, working: json)
        reloadWorking()
        statusMessage = "排列預覽 · Windows 螢幕為示範；連線後載入實際配置"
    }

    /// Refresh discovery without erasing saved or in-progress arrangements.
    func refreshDisplays() {
        if connectionState == "connected" {
            stopMacMode(resumeControl: false)
            stopControl()
            loadRemoteLayout()
        } else {
            updateDefault()
            if blocks.isEmpty { useDefault() } else { statusMessage = "已重新偵測；目前排列保留，可按還原預設使用新配置" }
        }
    }

    static func validationError(_ json: String) -> String? {
        let result = json.withCString { withFFI(ss_arrange_validate($0)) }
        guard let data = result.data(using: .utf8),
            let object = try? JSONSerialization.jsonObject(with: data) as? [String: Any]
        else {
            return "排列驗證失敗"
        }
        return object["ok"] as? Bool == true ? nil : object["error"] as? String ?? "排列格式無效"
    }

    func reloadWorking() {
        guard let data = layout.working.data(using: .utf8),
            let arrangement = try? JSONDecoder().decode(Arrangement.self, from: data)
        else {
            blocks = []
            inlineError = "排列格式無效"
            return
        }
        blocks = arrangement.blocks
        validateLive()
    }
    func validateLive() {
        inlineError = Self.validationError(layout.working).map { raw in
            blocks.sorted { $0.name.count > $1.name.count }.reduce(raw) { message, block in
                block.name.isEmpty
                    ? message : message.replacingOccurrences(of: block.name, with: displayName(for: block))
            }
        }
    }

    struct DragPreview {
        let blocks: [Block]
        let snapped: Bool
    }
    var nearGaps: [ArrangementGaps.Gap] {
        ArrangementGaps.nearby(blocks, anchor: blocks.first(where: { $0.id.hasPrefix("cg-") })?.id ?? blocks.first?.id)
    }
    func gapMessage(_ gap: ArrangementGaps.Gap) -> String {
        let first = blocks.first(where: { $0.id == gap.firstID }).map { displayName(for: $0) } ?? "螢幕"
        let second = blocks.first(where: { $0.id == gap.secondID }).map { displayName(for: $0) } ?? "螢幕"
        return "\(first) 與 \(second) 還隔 \(gap.distance) 點，游標無法直接跨越。"
    }
    func closeGap(_ gap: ArrangementGaps.Gap) {
        guard let block = blocks.first(where: { $0.id == gap.movingID }),
            let preview = dragPreview(id: gap.movingID, dx: gap.dx, dy: gap.dy, radius: 0),
            let moved = preview.blocks.first(where: { $0.id == gap.movingID }), moved.x == block.x + gap.dx,
            moved.y == block.y + gap.dy,
            let data = try? JSONEncoder().encode(Arrangement(blocks: preview.blocks)),
            let json = String(data: data, encoding: .utf8), Self.validationError(json) == nil
        else {
            inlineError = "此邊緣有其他螢幕阻擋，請拖曳調整排列"
            return
        }
        drag(id: gap.movingID, dx: gap.dx, dy: gap.dy, radius: 0)
    }
    func dragPreview(id: String, dx: Int64, dy: Int64, radius: Int64, attach: Bool = false) -> DragPreview? {
        let result = layout.working.withCString { json in
            id.withCString { withFFI(ss_arrange_magnetic_drag(json, $0, dx, dy, radius, attach)) }
        }
        struct Response: Decodable {
            let ok: Bool
            let snapped: Bool?
            let working: Arrangement?
        }
        guard let data = result.data(using: .utf8), let response = try? JSONDecoder().decode(Response.self, from: data),
            response.ok, let working = response.working
        else { return nil }
        return DragPreview(blocks: working.blocks, snapped: response.snapped ?? false)
    }
    func drag(id: String, dx: Int64, dy: Int64, radius: Int64 = 24) {
        stopMacMode(resumeControl: false)
        stopControl()
        guard let preview = dragPreview(id: id, dx: dx, dy: dy, radius: radius, attach: true),
            let data = try? JSONEncoder().encode(Arrangement(blocks: preview.blocks)),
            let json = String(data: data, encoding: .utf8)
        else {
            inlineError = "拖曳超出可用範圍"
            return
        }
        layout.replaceWorking(json)
        reloadWorking()
        statusMessage = preview.snapped ? "已貼齊鄰近螢幕，按套用保存排列" : "已保留可用位置"
    }
    private func nameKey(id: String) -> String {
        if let stable = remoteMonitors.first(where: { $0.id == id })?.stable_id,
            remoteMonitors.filter({ $0.stable_id == stable }).count == 1
        {
            return "windows:" + stable
        }
        if let stable = displayBindings.first(where: { $0.value == id })?.key { return "windows:" + stable }
        if let native = physicalDisplays.first(where: { $0.block.id == id }) { return "mac:" + (native.stableID ?? id) }
        return "id:" + id
    }
    private func automaticDisplayName(_ block: Block) -> String {
        let monitor = remoteMonitors.first(where: { $0.id == block.id })
        let windows =
            monitor != nil || block.dell || block.demo || displayBindings.values.contains(block.id)
            || block.name.contains("\\")
        return DisplayLabels.name(
            raw: block.name, windows: windows, internalDisplay: monitor?.is_internal,
            external: monitor?.is_internal == false, hostName: Host.current().localizedName ?? "")
    }
    func displayName(for block: Block) -> String {
        if let custom = displayNames[nameKey(id: block.id)], !custom.isEmpty { return custom }
        let name = automaticDisplayName(block)
        let same = blocks.filter { automaticDisplayName($0) == name }.sorted { nameKey(id: $0.id) < nameKey(id: $1.id) }
        if same.count > 1, let index = same.firstIndex(where: { $0.id == block.id }) { return "\(name) · \(index+1)" }
        return name
    }
    func displayIcon(for block: Block) -> String {
        if let native = physicalDisplays.first(where: { $0.block.id == block.id }) {
            return CGDisplayIsBuiltin(native.displayID) != 0 ? "laptopcomputer" : "display"
        }
        return remoteMonitors.first(where: { $0.id == block.id })?.is_internal == true ? "laptopcomputer" : "display"
    }
    func monitorName(_ monitor: RemoteMonitor) -> String {
        if let block = blocks.first(where: { $0.id == monitor.id }) { return displayName(for: block) }
        return displayNames[nameKey(id: monitor.id)]
            ?? DisplayLabels.name(
                raw: monitor.name, windows: true,
                internalDisplay: monitor.is_internal, external: monitor.is_internal == false, hostName: "")
    }
    func displaySource(for block: Block) -> String {
        if block.id == receiverMonitor && videoPhase == "active" { return "Mac 延伸桌面" }
        if remoteMonitors.contains(where: { $0.id == block.id }) || displayBindings.values.contains(block.id)
            || block.name.contains("\\") || block.dell || block.demo
        {
            return "Windows"
        }
        return "Mac"
    }
    func renameDisplay(id: String, name: String) {
        let value = name.trimmingCharacters(in: .whitespacesAndNewlines)
        let key = nameKey(id: id)
        if value.isEmpty { displayNames.removeValue(forKey: key) } else { displayNames[key] = String(value.prefix(48)) }
        statusMessage = "名稱已修改，按套用保存；留空可恢復自動名稱"
    }
    func apply() {
        stopMacMode(resumeControl: false)
        stopControl()
        validateLive()
        guard inlineError == nil else { return }
        var config: StoredConfigV1
        if case .found(let existing) = store.load() { config = existing } else { config = StoredConfigV1() }
        config.layout = layout.working
        config.displayNames = displayNames
        config.displayBindings = displayBindings
        config.receiverStableID = receiverStableID
        config.pairedPeer = expectedFingerprint
        config.lastAddress = remoteAddress
        config.automaticConnection = automaticConnection
        config.inputMethodShortcut = inputMethodShortcut.rawValue
        config.pointerGain = pointerGain
        config.scrollGain = scrollGain
        config.preferredMode = preferredMode
        config.peerName = String(peerDisplayName.prefix(64))
        config.savedAt = UInt64(Date().timeIntervalSince1970 * 1000)
        do {
            try store.save(config)
            layout.commit()
            baselineDisplayNames = displayNames
            savedAtText = Date().formatted(date: .omitted, time: .shortened)
            statusMessage = "排列已保存"
        } catch { alertMessage = "保存失敗：\(error)" }
    }
    func cancel() {
        stopMacMode(resumeControl: false)
        stopControl()
        layout.cancel()
        displayNames = baselineDisplayNames
        if case .found(let config) = store.load() { displayBindings = config.displayBindings ?? [:] }
        reloadWorking()
        statusMessage = "已還原上次套用的排列與名稱"
    }
    func restoreDefault() {
        stopMacMode(resumeControl: false)
        stopControl()
        guard let json = defaultJSON else { return }
        layout.restoreDefault(json)
        reloadWorking()
        statusMessage = "已還原預設預覽，按套用才會保存"
    }

    func createIdentity() {
        disconnect()
        let reply = session.identity()
        if reply["ok"] as? Bool == true {
            ownFingerprint = reply["fingerprint"] as? String ?? ""
            ownCertificatePath = reply["certificate_path"] as? String ?? ""
            connectionMessage = "本機身分已建立；請將公開憑證交給 Windows 並核對指紋"
        } else {
            connectionMessage = reply["error"] as? String ?? "身分建立失敗"
        }
    }
    func beginQuickPair() {
        let code = pairingCode.trimmingCharacters(in: .whitespacesAndNewlines)
        guard code.count == 6, code.utf8.allSatisfy({ (48...57).contains($0) }) else {
            pairingMessage = "請輸入 Windows 顯示的六位配對碼"
            return
        }
        guard let endpoints = PairingBridge.endpoints(remoteAddress) else {
            pairingMessage = "請先尋找 Windows，或輸入它顯示的區網 IPv4 位址"
            return
        }
        disconnect()
        guard
            let client = PairingBridge(
                directory: store.directory + "/identity", address: endpoints.pair, code: code,
                name: Host.current().localizedName ?? "Mac")
        else {
            pairingMessage = "無法開始配對，請確認 Windows 已顯示配對碼"
            return
        }
        remoteAddress = endpoints.control
        pairing = client
        pairingPhase = "connecting"
        pairingMessage = "正在驗證配對碼…"
        pairingCode = ""
        let timer = Timer(timeInterval: 0.2, repeats: true) { [weak self] _ in self?.pollPairing() }
        RunLoop.main.add(timer, forMode: .common)
        pairingTimer = timer
    }
    func pollPairing() {
        guard let snapshot = pairing?.status() else {
            cancelQuickPair()
            pairingPhase = "error"
            pairingMessage = "無法讀取配對狀態，請重試"
            return
        }
        pairingPhase = snapshot.phase
        pairingMessage = snapshot.message
        if snapshot.phase == "complete" {
            guard let fingerprint = snapshot.peer_fingerprint, fingerprint.count == 64 else {
                cancelQuickPair()
                pairingPhase = "error"
                pairingMessage = "配對結果無效"
                return
            }
            expectedFingerprint = fingerprint
            saveConnectionSettings()
            connectionMessage = "已記住此 Windows；請啟動 Windows 共享後點連線"
            pairingTimer?.invalidate()
            pairingTimer = nil
            pairing = nil
        } else if snapshot.phase == "error" {
            pairingTimer?.invalidate()
            pairingTimer = nil
            pairing = nil
        }
    }
    func cancelQuickPair() {
        guard pairing != nil || pairingTimer != nil else { return }
        pairingTimer?.invalidate()
        pairingTimer = nil
        pairing = nil
        pairingCode = ""
        pairingPhase = "idle"
        pairingMessage = "已取消配對；已配對裝置不受影響"
    }
    func trustPeer(certificate: String? = nil, fingerprint: String? = nil) {
        disconnect()
        let certificate = certificate ?? peerCertificate
        let fingerprint = (fingerprint ?? expectedFingerprint).trimmingCharacters(in: .whitespacesAndNewlines)
            .lowercased()
        guard !certificate.isEmpty, !fingerprint.isEmpty else {
            connectionMessage = "請選擇 Windows 公開憑證並輸入已核對的指紋"
            return
        }
        let reply = session.trust(certificate: certificate, fingerprint: fingerprint)
        connectionMessage =
            reply["ok"] as? Bool == true ? "已信任此 Windows 身分；Windows 也須信任本機公開憑證" : reply["error"] as? String ?? "配對失敗"
        if reply["ok"] as? Bool == true {
            expectedFingerprint = fingerprint
            saveConnectionSettings()
        }
    }
    func revokePeer() {
        disconnect()
        let reply = session.revoke(fingerprint: expectedFingerprint)
        connectionMessage = reply["ok"] as? Bool == true ? "已撤銷此 Windows 的信任" : reply["error"] as? String ?? "撤銷失敗"
        if reply["ok"] as? Bool == true {
            expectedFingerprint = ""
            peerDisplayName = ""
            saveConnectionSettings()
            pairingPhase = "idle"
            pairingMessage = "已忘記 Windows；下次連線需重新配對"
        }
    }
    func connect() {
        guard !remoteAddress.trimmingCharacters(in: .whitespaces).isEmpty else {
            connectionMessage = "請輸入 Windows IP:port"
            return
        }
        disconnect()
        connectionRetries = 2
        if expectedFingerprint.count == 64 { routeFingerprint = expectedFingerprint }
        openConnection(address: remoteAddress.trimmingCharacters(in: .whitespaces))
        if automaticConnection { findWindows() }
    }
    private func openConnection(address: String) {
        attemptedAddress = address
        session.connect(address: address)
        connectionState = "connecting"
        connectionMessage = "正在驗證 Windows 身分…"
        if statusTimer == nil {
            let timer = Timer(timeInterval: 0.2, repeats: true) { [weak self] _ in self?.pollConnection() }
            RunLoop.main.add(timer, forMode: .common)
            statusTimer = timer
        }
    }
    func pollConnection() {
        input.validateAvailability()
        if recoveryActive && Date() > recoveryDeadline {
            disconnect()
            connectionMessage = "重新連線已逾時，請確認 Windows Agent 與線路"
            linkMessage = connectionMessage
            return
        }
        if Date().timeIntervalSince(lastNetworkRead) > 5 { refreshNetwork() }
        if recoveryActive && connectionState != "connecting" && connectionState != "connected" {
            if Date() > recoveryDeadline || recoveryCandidates.isEmpty {
                recoveryActive = false
                statusTimer?.invalidate()
                statusTimer = nil
                linkMessage = "未找到可用連線；請確認線路與 Windows Agent，再手動連線"
                return
            }
            if Date() >= nextAttempt {
                let candidate = recoveryCandidates.removeFirst()
                openConnection(address: candidate.address)
            }
            return
        }
        pollLinkProbe()
        if recoveryActive && connectionState == "reconnecting" { return }
        guard let snapshot = session.status() else {
            disconnect()
            connectionState = "error"
            connectionMessage = "連線狀態讀取失敗"
            return
        }
        updateConnection(snapshot)
    }
    func updateConnection(_ snapshot: SessionSnapshot) {
        let previousState = connectionState
        if snapshot.state == "connected", let expected = routeFingerprint, snapshot.peer_fingerprint != expected {
            disconnect()
            recoveryBlocked = true
            connectionMessage = "新路徑的電腦身分不同，已停止連線"
            linkMessage = connectionMessage
            return
        }
        if connectionState != snapshot.state { connectionState = snapshot.state }
        if videoSupported != (snapshot.video_supported ?? false) { videoSupported = snapshot.video_supported ?? false }
        updateVideo(snapshot.video)
        if previousState != snapshot.state || Date().timeIntervalSince(lastNetworkPublication) >= 1 {
            networkSnapshot = snapshot.network
            let performance = displayStream.performance
            if pointerRoutingStats != input.routingStats { pointerRoutingStats = input.routingStats }
            if streamPerformance != performance { streamPerformance = performance }
            lastNetworkPublication = Date()
        }
        if snapshot.state == "connected" {
            connectionRetries = 0
            if previousState != "connected" && !recoveryActive { linkMessage = "已建立安全連線；下方會標示目前使用的網路介面" }
            if peerAppVersion != snapshot.peer_app_version { peerAppVersion = snapshot.peer_app_version }
            routeFingerprint = snapshot.peer_fingerprint
            if let saved = receiverStableID, let match = snapshot.monitors.first(where: { $0.stable_id == saved }),
                snapshot.monitors.filter({ $0.stable_id == saved }).count == 1, receiverMonitor != match.id
            {
                receiverMonitor = match.id
            }
            let external = snapshot.monitors.filter { $0.is_internal == false }
            if external.count == 1 && !snapshot.monitors.contains(where: { $0.id == receiverMonitor }) {
                receiverMonitor = external[0].id
            }
            if let report = snapshot.network?.remote { knownNetwork = report }
            if recoveryActive {
                recoveryActive = false
                recoveryCandidates = []
                resumeAvailable = true
                remoteAddress = attemptedAddress
                saveConnectionSettings()
                linkMessage = "已重新建立加密連線。鍵鼠與 Mac 延伸模式已停止，請確認後重新啟用"
            }
            if previousState != "connected" || remoteMonitors != snapshot.monitors {
                connectionMessage = "已建立加密連線；Windows 回報 \(snapshot.monitors.count) 台螢幕"
            }
            if remoteMonitors != snapshot.monitors {
                stopControl()
                remoteMonitors = snapshot.monitors
                if layout.working == layout.baseline {
                    let previous = blocks.sorted { $0.id < $1.id }
                    loadRemoteLayout()
                    let current = blocks.sorted { $0.id < $1.id }
                    if previous.count == current.count
                        && zip(previous, current).allSatisfy({ a, b in
                            a.id == b.id && a.x == b.x && a.y == b.y && a.width == b.width && a.height == b.height
                                && a.ppi == b.ppi && a.dell == b.dell
                        }) && Self.validationError(layout.working) == nil
                    {
                        layout.commit()
                        statusMessage = "已恢復原本的螢幕排列"
                        resumeAvailable = true
                    }
                }
            }
        } else {
            stopControl()
            remoteMonitors = []
            connectionMessage = snapshot.error ?? (snapshot.state == "connecting" ? "正在連線…" : "連線已中斷")
            if snapshot.state == "error" || snapshot.state == "disconnected" {
                stopMacMode(resumeControl: false)
                displayStream.stop()
                displayStream.onFrame = nil
                streamRequest = nil
                streamStarting = false
                resumeWindowsControl = false
                videoPhase = "off"
                videoMessage = "Windows 模式"
                deniedUntil[attemptedAddress] = Date().addingTimeInterval(30)
                if !RecoveryPolicy.retryable(snapshot.error) {
                    recoveryBlocked = true
                    recoveryActive = false
                    recoveryCandidates = []
                    connectionRetries = 0
                    statusTimer?.invalidate()
                    statusTimer = nil
                    linkMessage = "自動恢復已停止；請核對電腦身分與安全狀態，再手動連線"
                } else if recoveryActive {
                    nextAttempt = Date().addingTimeInterval(1)
                } else if connectionRetries > 0, RecoveryPolicy.retryable(snapshot.error),
                    NetworkEndpoint(attemptedAddress) != nil
                {
                    let count = connectionRetries
                    connectionRetries = 0
                    let candidate = LinkCandidate(
                        address: attemptedAddress,
                        adapter: NetworkAdapter(
                            id: "remembered", name: "已配對 Windows", kind: "other", up: true, addresses: [],
                            link_speed_bps: nil))
                    scheduleReconnect(Array(repeating: candidate, count: count), automatic: false)
                } else if automaticConnection && previousState == "connected", let knownNetwork,
                    routeFingerprint != nil, RecoveryPolicy.retryable(snapshot.error)
                {
                    let candidates = LinkCandidate.available(knownNetwork)
                    scheduleReconnect(candidates, automatic: true)
                } else {
                    statusTimer?.invalidate()
                    statusTimer = nil
                }
            }
        }
        if snapshot.state == "connected", automaticConnection, !checkingLink, Date().timeIntervalSince(lastProbe) > 30,
            let report = snapshot.network?.remote, snapshot.network?.report_age_ms ?? UInt64.max < 15_000
        {
            let current = report.adapter(endpoint: snapshot.network?.peer_endpoint)
            let currentWired =
                current.map { ["ethernet", "thunderbolt"].contains($0.kind) } == true
                && localNetwork.adapter(endpoint: snapshot.network?.local_endpoint).map {
                    ["ethernet", "thunderbolt"].contains($0.kind)
                } == true
            if !currentWired,
                let candidate = LinkCandidate.available(report).first(where: {
                    $0.priority == 0 && $0.address != snapshot.network?.peer_endpoint
                        && deniedUntil[$0.address, default: .distantPast] < Date()
                })
            {
                checkLink(candidate, automatic: true)
            }
        }
    }
    func disconnect() {
        resumeAfterWake = false
        resumeAvailable = false
        connectionRetries = 0
        peerAppVersion = nil
        recoveryBlocked = false
        cancelQuickPair()
        discovery.stop()
        discoveryTimer?.invalidate()
        discoveryTimer = nil
        probeFromDiscovery = false
        probe = nil
        probeCandidate = nil
        checkingLink = false
        recoveryActive = false
        recoveryCandidates = []
        knownNetwork = nil
        routeFingerprint = nil
        networkSnapshot = nil
        linkMessage = "已停止連線；自動重連也已取消"
        stopMacMode(resumeControl: false)
        stopControl()
        statusTimer?.invalidate()
        statusTimer = nil
        session.disconnect()
        connectionState = "disconnected"
        remoteMonitors = []
        connectionMessage = "尚未連線"
        videoSupported = false
        streamRequest = nil
        streamStarting = false
        resumeWindowsControl = false
        videoPhase = "off"
        videoMessage = "Windows 模式"
    }
    func saveConnectionSettings() {
        var config: StoredConfigV1
        switch store.load() {
        case .found(let found): config = found
        case .missing: config = StoredConfigV1()
        case .corrupt: return
        }
        config.pairedPeer = expectedFingerprint
        config.lastAddress = remoteAddress
        config.automaticConnection = automaticConnection
        config.inputMethodShortcut = inputMethodShortcut.rawValue
        config.pointerGain = pointerGain
        config.scrollGain = scrollGain
        config.preferredMode = preferredMode
        config.peerName = String(peerDisplayName.prefix(64))
        config.displayBindings = displayBindings
        config.receiverStableID = receiverStableID
        do { try store.save(config) } catch { alertMessage = "連線設定保存失敗：\(error)" }
    }
    func updateInputTuning() {
        let tuning = InputTuning(pointer: pointerGain, scroll: scrollGain)
        pointerGain = tuning.pointer
        scrollGain = tuning.scroll
        input.setTuning(tuning)
        saveConnectionSettings()
    }
    func findWindows() {
        refreshNetwork()
        discovery.start()
        guard discoveryTimer == nil else { return }
        let timer = Timer(timeInterval: 1, repeats: true) { [weak self] _ in
            guard let self else { return }
            if self.checkingLink && self.probeFromDiscovery {
                self.pollLinkProbe()
            } else if self.automaticConnection && !self.recoveryBlocked && !self.recoveryActive && !self.checkingLink
                && ["disconnected", "error"].contains(self.connectionState)
                && Date().timeIntervalSince(self.lastProbe) > 5
            {
                self.tryDiscoveredRecovery()
            }
        }
        RunLoop.main.add(timer, forMode: .common)
        discoveryTimer = timer
    }
    func chooseDiscovered(_ device: DiscoveredWindows) {
        peerDisplayName = String(device.name.prefix(64))
        if let address = device.preferredAddress(local: localNetwork) { remoteAddress = address }
        discoveryMessage = "已選擇 Windows；首次請輸入它顯示的一次性配對碼，已配對可直接連線"
    }
    private func tryDiscoveredRecovery() {
        let expected = routeFingerprint ?? expectedFingerprint
        guard !recoveryBlocked, expected.count == 64,
            let device = discoveredWindows.first(where: { $0.fingerprint == expected }),
            let address = device.preferredAddresses(local: localNetwork).first(where: {
                deniedUntil[$0, default: .distantPast] < Date()
            })
        else { return }
        routeFingerprint = expected
        lastProbe = Date()
        probe = session.discoveryProbe(address: address, fingerprint: expected)
        guard probe != nil else {
            linkMessage = "請先完成雙端配對，才能自動核對探索到的 Windows"
            return
        }
        probeCandidate = LinkCandidate(
            address: address,
            adapter: NetworkAdapter(
                id: device.id, name: device.name, kind: "other", up: true, addresses: [], link_speed_bps: nil))
        automaticProbe = true
        probeFromDiscovery = true
        checkingLink = true
        linkMessage = "正在驗證探索到的 Windows 身分…"
    }
    func refreshNetwork() {
        localNetwork = LocalNetworkInventory.read()
        lastNetworkRead = Date()
    }
    var linkCandidates: [LinkCandidate] { networkSnapshot?.remote.map(LinkCandidate.available) ?? [] }
    func cancelAutomaticRouting() {
        discovery.stop()
        discoveryTimer?.invalidate()
        discoveryTimer = nil
        saveConnectionSettings()
        if checkingLink && automaticProbe {
            probe = nil
            probeCandidate = nil
            checkingLink = false
        }
        if recoveryActive && recoveryAutomatic { disconnect() }
    }
    func checkLink(_ candidate: LinkCandidate, automatic: Bool = false) {
        guard connectionState == "connected", !checkingLink, linkCandidates.contains(candidate) else { return }
        probeFromDiscovery = false
        probe = session.probe(address: candidate.address)
        guard probe != nil else {
            linkMessage = "無法開始連線檢查"
            return
        }
        probeCandidate = candidate
        automaticProbe = automatic
        checkingLink = true
        lastProbe = Date()
        linkMessage = "正在核對此路徑的 Windows 身分：\(candidate.address)"
    }
    private func pollLinkProbe() {
        guard let probe, let candidate = probeCandidate, let result = probe.status(), result.state != "checking" else {
            return
        }
        self.probe = nil
        probeCandidate = nil
        checkingLink = false
        guard result.ok == true, result.peer_fingerprint == routeFingerprint else {
            deniedUntil[candidate.address] = Date().addingTimeInterval(30)
            linkMessage = "此路徑尚不可用或身分不符；保留目前連線"
            return
        }
        let observed = result.network?.adapter(endpoint: result.address)
        let verifiedCandidate = observed.map { LinkCandidate(address: candidate.address, adapter: $0) } ?? candidate
        if automaticProbe && !probeFromDiscovery
            && !verifiedCandidate.verifiedWired(localEndpoint: result.local_endpoint, inventory: localNetwork)
        {
            deniedUntil[candidate.address] = Date().addingTimeInterval(30)
            linkMessage = "此路徑可達，但未確認兩端皆走有線；保留目前連線"
            return
        }
        if let report = result.network { knownNetwork = report }
        probeFromDiscovery = false
        scheduleReconnect(
            [verifiedCandidate] + linkCandidates.filter { $0.address != candidate.address }, automatic: automaticProbe)
    }
    private func scheduleReconnect(_ candidates: [LinkCandidate], automatic: Bool) {
        probe = nil
        probeCandidate = nil
        checkingLink = false
        stopMacMode(resumeControl: false)
        stopControl()
        session.disconnect()
        remoteMonitors = []
        networkSnapshot = nil
        videoSupported = false
        streamRequest = nil
        streamStarting = false
        resumeWindowsControl = false
        videoPhase = "off"
        videoMessage = "Windows 模式"
        recoveryCandidates = Array(candidates.prefix(8))
        recoveryDeadline = Date().addingTimeInterval(30)
        nextAttempt = Date().addingTimeInterval(0.5)
        recoveryActive = true
        recoveryAutomatic = automatic
        if statusTimer == nil {
            let timer = Timer(timeInterval: 0.2, repeats: true) { [weak self] _ in self?.pollConnection() }
            RunLoop.main.add(timer, forMode: .common)
            statusTimer = timer
        }
        connectionState = "reconnecting"
        connectionMessage = "鍵鼠與串流已停止，正在重新選擇連線…"
        linkMessage = "只連向同一台已配對電腦；不重送之前的按鍵或自動恢復 Mac 模式"
    }
    /// Replace demo inventory with authenticated Windows monitors. Saved positions survive if IDs match.
    func loadRemoteLayout() {
        guard connectionState == "connected", !remoteMonitors.isEmpty else {
            connectionMessage = "請先連線並取得 Windows 螢幕資訊"
            return
        }
        let native = physicalDisplays
        let remoteIDs = Set(remoteMonitors.map(\.id))
        let fallback = blocks.first {
            !$0.demo && !remoteIDs.contains($0.id) && !displayBindings.values.contains($0.id)
        }
        let local = native.isEmpty ? fallback.map { [$0] } ?? [] : native.map(\.block)
        guard !local.isEmpty, local.count + remoteMonitors.count <= 8 else {
            connectionMessage = "目前支援一台 Mac 與一台 Windows，合計最多 8 個螢幕；不限定品牌或筆電／桌機。"
            return
        }
        guard Set(blocks.map(\.id)).count == blocks.count,
            remoteIDs.count == remoteMonitors.count, remoteIDs.isDisjoint(with: Set(local.map(\.id)))
        else {
            connectionMessage = "螢幕識別碼重複，無法建立排列"
            return
        }
        let current = Dictionary(uniqueKeysWithValues: blocks.map { ($0.id, $0) })
        var arranged = local.map { native -> Block in
            var block = native
            if let prior = current[block.id] {
                block.x = prior.x
                block.y = prior.y
            }
            return block
        }
        let right = local.max(by: { $0.x + $0.width < $1.x + $1.width })!
        var nextX = right.x + right.width
        var defaults = local
        let external = remoteMonitors.filter { $0.is_internal == false }
        if !remoteIDs.contains(receiverMonitor), external.count == 1 { receiverMonitor = external[0].id }
        let ordered = remoteMonitors.enumerated().sorted { a, b in
            if (a.element.is_internal == true) != (b.element.is_internal == true) {
                return a.element.is_internal == true
            }
            return a.offset < b.offset
        }.map(\.element)
        let stableCounts = Dictionary(grouping: remoteMonitors.compactMap(\.stable_id), by: { $0 }).mapValues(\.count)
        var nextBindings: [String: String] = [:]
        for monitor in ordered {
            guard (1...32768).contains(monitor.width), (1...32768).contains(monitor.height),
                (-1_073_741_824...1_073_741_824).contains(monitor.x),
                (-1_073_741_824...1_073_741_824).contains(monitor.y),
                (50...400).contains(monitor.scale)
            else {
                connectionMessage = "Windows 螢幕資料無效"
                return
            }
            let width = max(1, monitor.width * 100 / Int64(monitor.scale))
            let height = max(1, monitor.height * 100 / Int64(monitor.scale))
            let stable = monitor.stable_id.flatMap { stableCounts[$0] == 1 ? $0 : nil }
            let savedID = stable.flatMap { displayBindings[$0] }
            let reusedByOther = stable != nil && savedID == nil && displayBindings.values.contains(monitor.id)
            let prior = reusedByOther ? nil : current[savedID ?? monitor.id]
            if let stable { nextBindings[stable] = monitor.id }
            let base = Block(
                id: monitor.id, name: monitor.name, x: nextX, y: right.y, width: width, height: height,
                ppi: monitor.scale, dell: monitor.id == receiverMonitor)
            defaults.append(base)
            var block = base
            block.x = prior?.x ?? nextX
            block.y = prior?.y ?? right.y
            arranged.append(block)
            nextX += width
        }
        if let data = try? JSONEncoder().encode(Arrangement(blocks: arranged)),
            let json = String(data: data, encoding: .utf8)
        {
            layout.replaceWorking(json)
            demoMode = false
            displayBindings = nextBindings
            if let data = try? JSONEncoder().encode(Arrangement(blocks: defaults)),
                let value = String(data: data, encoding: .utf8), Self.validationError(value) == nil
            {
                defaultJSON = value
            }
            reloadWorking()
            statusMessage = "已載入 \(local.count) 個 Mac 螢幕與 \(remoteMonitors.count) 個 Windows 螢幕；拖曳後按套用"
            connectionMessage = statusMessage
        }
    }
    func startControl() {
        resumeAvailable = false
        refreshPermissions()
        guard connectionState == "connected", !remoteMonitors.isEmpty, layout.working == layout.baseline,
            ["off", "error", "active"].contains(videoPhase)
        else {
            connectionMessage = "請先完成連線，載入真實螢幕並套用排列"
            return
        }
        input.send = { [weak self] in self?.session.send($0) ?? false }
        input.inputMethodShortcut = inputMethodShortcut
        input.setTuning(InputTuning(pointer: pointerGain, scroll: scrollGain))
        controlGeneration &+= 1
        let generation = controlGeneration
        input.onStop = { [weak self] reason, disposition in
            guard let self, self.controlGeneration == generation else { return }
            self.handleInputStop(reason: reason, disposition: disposition)
        }
        input.onRecovery = { [weak self] reason in self?.connectionMessage = reason }
        input.onOwnership = { [weak self] in self?.remoteOwnership = $0 }
        do {
            let physical = physicalDisplays
            var native = Dictionary(uniqueKeysWithValues: physical.map { ($0.block.id, $0.bounds) })
            let primary =
                physical.first(where: { $0.primary })?.block
                ?? blocks.first { block in !remoteMonitors.contains(where: { $0.id == block.id }) }
            // Injected test previews have no native inventory; production always has a main display.
            if physical.isEmpty, let local = blocks.first(where: { !remoteMonitors.map(\.id).contains($0.id) }) {
                native[local.id] = CGDisplayBounds(CGMainDisplayID())
            }
            if videoPhase == "active" { native[receiverMonitor] = displayStream.bounds }
            let windows = videoPhase == "active" ? remoteMonitors.filter { $0.id != receiverMonitor } : remoteMonitors
            try input.start(
                layout: layout.baseline, blocks: blocks, monitors: windows, nativeSurfaces: native,
                primaryID: primary?.id,
                physicalDisplays: Dictionary(uniqueKeysWithValues: physical.map { ($0.block.id, $0.displayID) }),
                virtualDisplayID: videoPhase == "active" ? displayStream.displayID : 0)
            controlling = true
            connectionMessage = "控制已啟用；游標跨入 Windows 即可操作。Ctrl＋Option＋Escape 停止"
        } catch {
            controlling = false
            connectionMessage = error.localizedDescription
        }
    }
    func selectReceiver(_ id: String) {
        guard ["off", "error"].contains(videoPhase) else { return }
        receiverMonitor = id
        let stable = remoteMonitors.first(where: { $0.id == id })?.stable_id
        receiverStableID = stable.flatMap { value in
            remoteMonitors.filter { $0.stable_id == value }.count == 1 ? value : nil
        }
        saveConnectionSettings()
    }
    func startMacMode() {
        preferredMode = "mac"
        saveConnectionSettings()
        resumeAvailable = false
        refreshPermissions()
        if let monitor = remoteMonitors.first(where: { $0.id == receiverMonitor }), let stable = monitor.stable_id,
            remoteMonitors.filter({ $0.stable_id == stable }).count == 1
        {
            receiverStableID = stable
            saveConnectionSettings()
        }
        guard macModeTargetReady,
            layout.baseline == layout.working, AppState.validationError(layout.baseline) == nil,
            remoteMonitors.contains(where: { $0.id == receiverMonitor }), videoPhase == "off" || videoPhase == "error"
        else {
            videoMessage = "請先連線、載入並套用排列，再選擇接收螢幕"
            return
        }
        guard AXIsProcessTrusted() else {
            videoMessage = "請先授予輔助使用權限，再啟用 Mac 延伸模式"
            return
        }
        stopControl()
        do {
            try displayStream.create()
            guard let request = session.prepareStream(monitor: receiverMonitor) else {
                throw DisplayStreamEngine.StreamError.message("Windows 尚未準備好接收此螢幕")
            }
            streamRequest = request
            videoPhase = "preparing"
            videoMessage = "正在準備 Mac 延伸桌面…"
            displayStream.onError = { [weak self] message in
                guard self?.streamRequest == request else { return }
                self?.stopMacMode(resumeControl: false)
                self?.videoMessage = message
            }
        } catch {
            displayStream.stop()
            videoMessage = error.localizedDescription
            videoPhase = "error"
        }
    }
    private func updateVideo(_ snapshot: VideoSnapshot?) {
        guard let snapshot else { return }
        guard let request = streamRequest else { return }
        guard request == snapshot.stream_id else { return }
        if snapshot.phase == "ready" && !streamStarting {
            streamStarting = true
            guard let sender = session.videoSender(stream: request) else {
                stopMacMode(resumeControl: false)
                videoMessage = "影像通道建立失敗"
                return
            }
            displayStream.onFrame = { data, frame in sender.send(data, frame: frame) }
            Task { @MainActor [weak self] in
                guard let self, self.streamRequest == request else { return }
                do { try await self.displayStream.start() } catch {
                    if self.streamRequest == request {
                        self.stopMacMode(resumeControl: false)
                        self.videoMessage = error.localizedDescription
                    }
                }
            }
        }
        if snapshot.phase == "active" && videoPhase != "active" {
            videoPhase = "active"
            videoMessage = "所選螢幕已顯示 Mac 延伸桌面"
            startControl()
            if !controlling {
                stopMacMode(resumeControl: false)
                videoMessage = "輸入路由無法啟用，已恢復 Windows：" + connectionMessage
            }
        } else if snapshot.phase == "error" || snapshot.phase == "off" {
            stopControl()
            displayStream.stop()
            displayStream.onFrame = nil
            videoPhase = snapshot.phase
            videoMessage = snapshot.error ?? "Windows 模式"
            streamRequest = nil
            streamStarting = false
            let resume = resumeWindowsControl && snapshot.phase == "off" && connectionState == "connected"
            resumeWindowsControl = false
            if resume { startControl() }
        } else if videoPhase != "active" {
            videoPhase = snapshot.phase
        }
    }
    func stopMacMode(resumeControl: Bool = true) {
        guard streamRequest != nil || displayStream.displayID != 0 else { return }
        resumeWindowsControl = resumeControl && controlling && videoPhase == "active"
        stopControl()
        session.stopStream()
        displayStream.stop()
        displayStream.onFrame = nil
        streamStarting = false
        videoPhase = "stopping"
        videoMessage = "正在恢復 Windows 桌面…"
    }
    func handleInputStop(reason: String, disposition: InputStopDisposition) {
        controlling = false
        remoteOwnership = false
        connectionMessage = reason
        guard disposition == .disconnect else { return }
        let generation = controlGeneration
        // Never wait for session teardown in an event-tap callback. A queued
        // stop must not tear down a newer control lifetime or connection.
        DispatchQueue.main.async { [weak self] in
            guard let self, self.controlGeneration == generation else { return }
            self.disconnect()
            self.connectionMessage = reason
            self.linkMessage = "緊急／環境停止已取消自動重連；請手動重新連線"
        }
    }
    /// Starts an opt-in pointer trace. It ends by itself after 60 seconds and is
    /// never started automatically. Only positions and routing decisions are kept.
    func startPointerTrace() {
        guard !pointerTraceActive else { return }
        input.beginTrace(PointerTraceRecorder())
        pointerTraceActive = true
        pointerTraceMessage = "錄製中，最長 \(Int(PointerTraceRecorder.duration)) 秒；請重現游標問題"
        let timer = Timer(timeInterval: PointerTraceRecorder.duration, repeats: false) { [weak self] _ in
            self?.stopPointerTrace()
        }
        RunLoop.main.add(timer, forMode: .common)
        pointerTraceTimer = timer
    }
    func stopPointerTrace() {
        pointerTraceTimer?.invalidate()
        pointerTraceTimer = nil
        guard pointerTraceActive else { return }
        pointerTraceActive = false
        guard let recorder = input.endTrace(), !recorder.entries.isEmpty else {
            pointerTraceMessage = "沒有錄到游標事件；請先啟用鍵鼠控制再錄製"
            return
        }
        let version = Bundle.main.object(forInfoDictionaryKey: "CFBundleVersion") as? String ?? "development"
        do {
            let file = try recorder.write(directory: ConfigStore.defaultDirectory(), appVersion: version)
            pointerTraceFile = file
            pointerTraceMessage =
                "已儲存 \(recorder.entries.count) 筆" + (recorder.isFull ? "（已達上限）" : "") + "：\(file.lastPathComponent)"
        } catch {
            pointerTraceMessage = "游標軌跡儲存失敗：\(error.localizedDescription)"
        }
    }
    func stopControl() {
        controlGeneration &+= 1
        input.stop()
        if controlling && connectionState == "connected" {
            connectionMessage = "鍵鼠控制已停止；Mac 已恢復本機操作"
        }
        controlling = false
        remoteOwnership = false
    }
}
