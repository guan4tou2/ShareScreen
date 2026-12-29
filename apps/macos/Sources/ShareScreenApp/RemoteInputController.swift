import AppKit
import Carbon
import CoreGraphics

/// Native event tap on the main run loop; the transport callback must never block.
final class RemoteInputController {
    private weak var deskSession: SessionBridge?
    private var deskTimer: Timer?
    private var deskBuffer = [Int32](repeating: 0, count: 768)
    private var deskStatus: ((String?) -> Void)?
    private var deskEdges = [DeskEdge]()
    private var deskAccepted = false
    private var deskActive = false
    private let deskInput = ReverseInput()
    private var tap: CFMachPort?
    private var source: CFRunLoopSource?
    private var router: NativeInputRouter?
    private var local: AppState.Block?
    private var blocks: [AppState.Block] = []
    private var macSurfaces: [String: CGRect] = [:] {
        didSet {
            guard macSurfaces != oldValue else { return }
            geometry?.surfaces = macSurfaces
            if geometry != nil { trace?.append(PointerTraceEntry(event: .surfaces, surfaces: macSurfaces)) }
        }
    }
    private var geometry: PointerRouter.Geometry?
    private var layoutJSON = ""
    private var trace: PointerTraceRecorder?
    private var physicalDisplays: [String: CGDirectDisplayID] = [:]
    private var virtualDisplayID: CGDirectDisplayID = 0
    private let displayGate = DisplayInventoryGate()
    private var displayObserverRegistered = false
    private static let displayChanged: CGDisplayReconfigurationCallBack = { _, _, ref in
        guard let ref else { return }
        Unmanaged<DisplayInventoryGate>.fromOpaque(ref).takeUnretainedValue().invalidate()
    }
    private var monitors: [String: RemoteMonitor] = [:]
    private var point = CGPoint.zero
    private var remote = false
    private var foreground = ForegroundWatch()
    private var nativeSurfaceID: String?
    private var handoffBarrier = PointerHandoffBarrier()
    private(set) var routingStats = PointerRoutingStats()
    private let cursorCapture = RemoteCursorCapture()
    private var localKeys = Set<UInt16>()
    private var remoteModifiers = Set<UInt16>()
    private var remoteKeys = Set<UInt16>()
    private var inputMethodGesture = InputMethodGesture()
    var inputMethodShortcut: InputMethodShortcut = .shift
    var options = InputOptions()
    /// Edge rules that keep the pointer on the Mac; settings survive restarts of control.
    var crossingSettings: EdgeCrossingGuard.Settings {
        get { crossing.settings }
        set { crossing.settings = newValue }
    }
    private var crossing = EdgeCrossingGuard()
    /// Control＋Option＋L: the pointer stays on the computer it is on, in both directions.
    private(set) var pointerLocked = false
    /// The lock key went down; its key-up must not reach either computer.
    private var lockKeyHeld = false
    /// Locked, and whether the pointer is on the other computer.
    var onPointerLock: ((Bool, Bool) -> Void)?
    /// The front app fills a Mac display; asked at most once a second per display.
    private var fullScreenCache: (display: CGRect, time: UInt64, value: Bool)?
    private var tuning = InputTuning.recommended
    /// Keys and buttons of Windows's own devices held down on this Mac (applyShared).
    private var sharedKeys = Set<UInt16>()
    private var sharedButtons = Set<Bool>()
    private var sharedScroll = (horizontal: 0, vertical: 0)
    /// Fractions of a point the scaled mouse motion has not yet sent.
    private var sharedCarry = (x: 0.0, y: 0.0)
    /// The pointer is on Windows now.
    var pointerOnPeer: Bool { remote }
    private var motionScale = InputMotionScale()
    /// Speed of Windows's own mouse, set from the settings (InputTuning.sharedGain).
    var sharedGain = InputTuning.sharedRecommended
    func setTuning(_ tuning: InputTuning) {
        self.tuning = tuning
        motionScale.reset()
        scrollDelivery.reset()
        traceReset("tuning", scaleReset: true, gain: tuning.pointer)
    }
    /// Opt-in pointer trace. Records positions and routing decisions only.
    func beginTrace(_ recorder: PointerTraceRecorder) {
        trace = recorder
        if tap != nil { traceStart() }
    }
    func endTrace() -> PointerTraceRecorder? {
        defer { trace = nil }
        return trace
    }
    private var routerState: PointerRouter.State {
        PointerRouter.State(point: point, remote: remote, surfaceID: nativeSurfaceID)
    }
    private func traceStart() {
        guard let trace, let geometry else { return }
        trace.append(
            PointerTraceEntry(
                event: .start, state: routerState, layout: layoutJSON, localID: geometry.local.id,
                blocks: geometry.blocks, surfaces: geometry.surfaces, monitors: Array(geometry.monitors.values),
                gain: tuning.pointer))
    }
    private func traceReset(_ note: String, scaleReset: Bool = false, positionedAt: UInt64? = nil, gain: Double? = nil)
    {
        guard let trace, geometry != nil else { return }
        trace.append(
            PointerTraceEntry(
                event: .reset, state: routerState, positionedAt: positionedAt, gain: gain,
                scaleReset: scaleReset ? true : nil, note: note))
    }
    private var localButtons = Set<String>()
    private let injectionTag: Int64 = 0x53534352
    var send: (([String: Any]) -> Bool)?
    var onStop: ((String, InputStopDisposition) -> Void)?
    var onRecovery: ((String) -> Void)?
    /// Nanoseconds the current motion event waited before this callback ran.
    private var eventWait: UInt64 = 0
    private var waitMicros: UInt32? { eventWait > 0 ? UInt32(clamping: eventWait / 1000) : nil }
    /// Native location of each motion event while the Mac owns the pointer.
    var onMacPointer: ((CGPoint) -> Void)?
    /// Informational only: control continues. Each distinct notice is reported once per start.
    var onNotice: ((String) -> Void)?
    private var reportedNotices = Set<String>()
    private var recoveryBudget = EventTapRecoveryBudget()
    private var spaceObserver: NSObjectProtocol?
    private var scrollTimer: Timer?
    private var scrollDelivery = ContinuousScrollDelivery()
    var onOwnership: ((Bool) -> Void)?
    var isRunning: Bool { tap != nil }

    func start(
        layout: String, blocks: [AppState.Block], monitors: [RemoteMonitor], nativeSurfaces: [String: CGRect] = [:],
        primaryID: String? = nil, physicalDisplays: [String: CGDirectDisplayID] = [:],
        virtualDisplayID: CGDirectDisplayID = 0
    ) throws {
        stop()
        guard AXIsProcessTrusted() else { throw ControlError.message("請先在系統設定授予 ShareScreen 輔助使用權限") }
        guard !IsSecureEventInputEnabled() else { throw ControlError.message("目前啟用安全輸入，請關閉密碼輸入畫面後再開始控制") }
        guard blocks.count <= 8, monitors.count <= 7, !nativeSurfaces.isEmpty,
            Set(monitors.map(\.id)).count == monitors.count,
            monitors.allSatisfy({
                (1...32768).contains($0.width) && (1...32768).contains($0.height) && (50...400).contains($0.scale)
            }),
            Set(monitors.map(\.id)).isSubset(of: Set(blocks.map(\.id))),
            AppState.validationError(layout) == nil,
            let local = blocks.first(where: { $0.id == primaryID }),
            Set(nativeSurfaces.keys).isSubset(of: Set(blocks.map(\.id))),
            Set(nativeSurfaces.keys).isDisjoint(with: Set(monitors.map(\.id))),
            blocks.count == monitors.count + nativeSurfaces.count
        else {
            throw ControlError.message("排列需包含本機 Mac 與已連線的對方螢幕，請重新載入遠端配置並套用")
        }
        self.router = try NativeInputRouter(layout: layout, ids: blocks.map(\.id))
        crossing.reset()
        pointerLocked = false
        lockKeyHeld = false
        fullScreenCache = nil
        layoutJSON = layout
        let bounds = CGDisplayBounds(CGMainDisplayID())
        guard local.width == Int64(bounds.width), local.height == Int64(bounds.height) else {
            throw ControlError.message("Mac 解析度已變更，請重新載入螢幕資訊並套用排列")
        }
        guard
            monitors.allSatisfy({ monitor in
                blocks.contains(where: {
                    $0.id == monitor.id && $0.width == max(1, monitor.width * 100 / Int64(monitor.scale))
                        && $0.height == max(1, monitor.height * 100 / Int64(monitor.scale))
                })
            })
        else { throw ControlError.message("對方螢幕配置已變更，請重新載入並套用排列") }
        self.local = local
        self.macSurfaces = nativeSurfaces
        self.physicalDisplays = physicalDisplays
        self.virtualDisplayID = virtualDisplayID
        guard
            physicalDisplays.allSatisfy({ id, _ in
                guard let bounds = nativeSurfaces[id] else { return false }
                return blocks.contains {
                    $0.id == id && $0.width == Int64(bounds.width) && $0.height == Int64(bounds.height)
                }
            }), physicalInventoryValid()
        else {
            throw ControlError.message("Mac 螢幕配置已變更，請重新載入並套用排列")
        }
        self.blocks = blocks
        self.monitors = Dictionary(uniqueKeysWithValues: monitors.map { ($0.id, $0) })
        nativeSurfaceID = nil
        routingStats = PointerRoutingStats()
        handoffBarrier.reset()
        motionScale.reset()
        reportedNotices.removeAll()
        geometry = PointerRouter.Geometry(
            local: local, blocks: blocks, surfaces: nativeSurfaces, monitors: self.monitors)
        traceStart()
        let mask: CGEventMask = [
            CGEventType.mouseMoved, .leftMouseDragged, .rightMouseDragged,
            .leftMouseDown, .leftMouseUp, .rightMouseDown, .rightMouseUp, .scrollWheel,
            .otherMouseDown, .otherMouseUp, .otherMouseDragged,
            .keyDown, .keyUp, .flagsChanged,
        ].reduce(0) { $0 | (1 << $1.rawValue) }
        let ref = Unmanaged.passUnretained(self).toOpaque()
        guard
            let port = CGEvent.tapCreate(
                tap: .cgSessionEventTap, place: .headInsertEventTap,
                options: .defaultTap, eventsOfInterest: mask,
                callback: { _, type, event, ref in
                    guard let ref else { return Unmanaged.passUnretained(event) }
                    return Unmanaged<RemoteInputController>.fromOpaque(ref).takeUnretainedValue().process(type, event)
                }, userInfo: ref)
        else {
            throw ControlError.message("無法建立輸入擷取；請檢查輔助使用與輸入監控權限")
        }
        tap = port
        displayGate.invalidate()
        displayObserverRegistered =
            CGDisplayRegisterReconfigurationCallback(
                Self.displayChanged, Unmanaged.passUnretained(displayGate).toOpaque()) == .success
        source = CFMachPortCreateRunLoopSource(kCFAllocatorDefault, port, 0)
        if let source { CFRunLoopAddSource(CFRunLoopGetMain(), source, .commonModes) }
        CGEvent.tapEnable(tap: port, enable: true)
        recoveryBudget = EventTapRecoveryBudget()
        spaceObserver = NSWorkspace.shared.notificationCenter.addObserver(
            forName: NSWorkspace.activeSpaceDidChangeNotification, object: nil, queue: .main
        ) { [weak self] _ in
            guard let self else { return }
            if let blocked = EnvironmentStop.current() {
                self.stop(reason: blocked.reason, disposition: blocked.disposition)
                return
            }
            self.nativeSurfaceID = nil
            self.displayGate.invalidate()
            self.traceReset("space")
            if self.tap.map({ !CGEvent.tapIsEnabled(tap: $0) }) == true {
                if !self.recoverTap() { self.stop(reason: "切換桌面後輸入擷取尚未就緒；連線保留，請重新啟用鍵鼠控制", disposition: .pause) }
            }
        }

    }

    func stop(reason: String? = nil, disposition: InputStopDisposition = .disconnect) {
        stopDesk()
        if let spaceObserver { NSWorkspace.shared.notificationCenter.removeObserver(spaceObserver) }
        spaceObserver = nil
        if displayObserverRegistered {
            CGDisplayRemoveReconfigurationCallback(
                Self.displayChanged, Unmanaged.passUnretained(displayGate).toOpaque())
            displayObserverRegistered = false
        }
        displayGate.invalidate()
        scrollTimer?.invalidate()
        scrollTimer = nil
        scrollDelivery.reset()
        let restoreNativeCursor = tap != nil && macSurfaces.keys.contains { physicalDisplays[$0] == nil }
        if remote { _ = send?(["kind": "release_all"]) }
        remote = false
        handoffBarrier.reset()
        motionScale.reset()
        remoteModifiers.removeAll()
        remoteKeys.removeAll()
        inputMethodGesture.reset()
        localKeys.removeAll()
        localButtons.removeAll()
        let cursorError = cursorCapture.restore()
        if let tap {
            CGEvent.tapEnable(tap: tap, enable: false)
            CFMachPortInvalidate(tap)
        }
        if let source { CFRunLoopRemoveSource(CFRunLoopGetMain(), source, .commonModes) }
        tap = nil
        source = nil
        traceReset("stop", scaleReset: true)
        router = nil
        geometry = nil
        onOwnership?(false)
        if restoreNativeCursor {
            let main = CGDisplayBounds(CGMainDisplayID())
            if let position = CGEvent(source: nil)?.location,
                !physicalDisplays.keys.contains(where: { macSurfaces[$0]?.contains(position) == true })
            {
                CGWarpMouseCursorPosition(CGPoint(x: main.midX, y: main.midY))
                Self.endWarpSuppression()
            }
        }
        if let cursorError {
            onStop?((reason.map { $0 + "；" } ?? "") + cursorError, .disconnect)
        } else if let reason {
            onStop?(reason, disposition)
        }
    }
    deinit { stop() }
    private func physicalInventoryValid() -> Bool {
        guard !physicalDisplays.isEmpty else { return true }
        var ids = [CGDirectDisplayID](repeating: 0, count: 32)
        var count: UInt32 = 0
        guard CGGetActiveDisplayList(32, &ids, &count) == .success else { return false }
        let actual = Set(
            ids.prefix(Int(count)).filter {
                $0 != virtualDisplayID && CGDisplayMirrorsDisplay($0) == kCGNullDirectDisplay
            })
        return actual == Set(physicalDisplays.values)
            && physicalDisplays.allSatisfy { id, display in
                CGDisplayIsActive(display) != 0 && macSurfaces[id] == CGDisplayBounds(display)
            }
    }
    private func displayInventoryValid(force: Bool = false) -> Bool {
        // If observation registration fails, preserve the original per-event
        // checks rather than silently trusting an unobserved display topology.
        displayGate.check(force: force || !displayObserverRegistered) {
            guard physicalInventoryValid() else { return false }
            if virtualDisplayID != 0, let id = macSurfaces.keys.first(where: { physicalDisplays[$0] == nil }),
                let prior = macSurfaces[id]
            {
                let current = CGDisplayBounds(virtualDisplayID)
                guard CGDisplayIsActive(virtualDisplayID) != 0, current.width == prior.width,
                    current.height == prior.height
                else { return false }
                macSurfaces[id] = current
            }
            return true
        }
    }
    func validateAvailability() {
        if !remote && cursorCapture.needsRestore {
            if let error = cursorCapture.restore() { onStop?(error, .disconnect) }
        }
        guard let tap else { return }
        if !displayInventoryValid(force: true) {
            stop(reason: "Mac 螢幕配置已變更，已恢復本機操作")
            return
        }
        if remote,
            let lost = foreground.check(
                now: DispatchTime.now().uptimeNanoseconds, active: NSRunningApplication.current.isActive)
        {
            ConnectionLog.logger.notice("foreground \(lost == .lost ? "lost" : "never gained", privacy: .public)")
            stop(
                reason: lost == .lost
                    ? "Mac 前景操作已接管；連線保留，可重新啟用鍵鼠控制"
                    : "macOS 沒有讓 ShareScreen 取得前景；連線保留，請重新啟用鍵鼠控制",
                disposition: .pause)
            return
        }
        if IsSecureEventInputEnabled() {
            stop(reason: EnvironmentStop.secureInput.reason, disposition: .pause)
            return
        }
        if !CGEvent.tapIsEnabled(tap: tap) {
            stop(reason: "輸入擷取已停用；連線保留，請重新啟用鍵鼠控制", disposition: .pause)
        }
    }
    private func transmit(_ input: [String: Any]) -> Bool {
        if send?(input) == true { return true }
        stop(reason: "遠端傳送失敗，已恢復本機輸入")
        return false
    }
    private func frontAppFills(_ display: CGRect, now: UInt64) -> Bool {
        if let cached = fullScreenCache, cached.display == display, now &- cached.time < 1_000_000_000 {
            return cached.value
        }
        let value = Self.frontAppFillsDisplay(display)
        fullScreenCache = (display, now, value)
        return value
    }
    /// Window bounds and owners are readable without the Screen Recording permission.
    static func frontAppFillsDisplay(_ display: CGRect) -> Bool {
        guard let front = NSWorkspace.shared.frontmostApplication,
            front.processIdentifier != ProcessInfo.processInfo.processIdentifier,
            let list = CGWindowListCopyWindowInfo([.optionOnScreenOnly, .excludeDesktopElements], kCGNullWindowID)
                as? [[String: Any]]
        else { return false }
        let windows = list.compactMap { info -> CGRect? in
            guard (info[kCGWindowOwnerPID as String] as? Int32) == front.processIdentifier,
                (info[kCGWindowLayer as String] as? Int) == 0,
                let bounds = info[kCGWindowBounds as String] as? NSDictionary
            else { return nil }
            return CGRect(dictionaryRepresentation: bounds as CFDictionary)
        }
        return EdgeCrossingGuard.fills(windows, display: display)
    }
    private func sample(_ type: CGEventType, _ event: CGEvent) -> PointerSample {
        PointerSample(
            kind: type == .leftMouseDragged ? .leftDrag : type == .rightMouseDragged ? .rightDrag : .move,
            timestamp: event.timestamp, x: event.location.x, y: event.location.y,
            dx: event.getIntegerValueField(.mouseEventDeltaX), dy: event.getIntegerValueField(.mouseEventDeltaY),
            leftHeld: localButtons.contains("left"))
    }
    private func releaseLocalHeldInputs() {
        for code in localKeys {
            if let up = CGEvent(keyboardEventSource: nil, virtualKey: code, keyDown: false) {
                if KeyMapping.modifierFlag(code) != nil { up.type = .flagsChanged }
                up.flags = []
                up.setIntegerValueField(.eventSourceUserData, value: injectionTag)
                up.post(tap: .cghidEventTap)
            }
        }
        for button in localButtons {
            let type: CGEventType = button == "left" ? .leftMouseUp : .rightMouseUp
            if let up = CGEvent(
                mouseEventSource: nil, mouseType: type, mouseCursorPosition: CGEvent(source: nil)?.location ?? .zero,
                mouseButton: button == "left" ? .left : .right)
            {
                up.setIntegerValueField(.eventSourceUserData, value: injectionTag)
                up.post(tap: .cghidEventTap)
            }
        }
        localKeys.removeAll()
        localButtons.removeAll()
    }
    // MARK: - Event dispatch

    /// Entry point of the event tap. Order matters: tap health, our own injected
    /// events, secure input and the emergency key are checked before any routing.
    private func process(_ type: CGEventType, _ event: CGEvent) -> Unmanaged<CGEvent>? {
        // While Windows owns the pointer, a drag with an unsupported button held
        // must still move the pointer; the button itself is ignored below.
        let measuresMotion =
            [CGEventType.mouseMoved, .leftMouseDragged, .rightMouseDragged].contains(type)
            || (remote && type == .otherMouseDragged)
        let started = measuresMotion ? DispatchTime.now().uptimeNanoseconds : 0
        // Event timestamps use the same monotonic clock. A zero timestamp is unknown.
        eventWait = measuresMotion && event.timestamp > 0 && started > event.timestamp ? started - event.timestamp : 0
        if measuresMotion && event.timestamp > 0 && event.timestamp <= started {
            routingStats.recordWait(nanoseconds: eventWait)
        }
        defer {
            if measuresMotion { routingStats.recordMove(nanoseconds: DispatchTime.now().uptimeNanoseconds - started) }
        }
        let pass = Unmanaged.passUnretained(event)
        if type == .tapDisabledByTimeout || type == .tapDisabledByUserInput {
            handleTapDisabled(type)
            return pass
        }
        if event.getIntegerValueField(.eventSourceUserData) == injectionTag { return pass }
        if IsSecureEventInputEnabled() {
            stop(reason: EnvironmentStop.secureInput.reason, disposition: .pause)
            return pass
        }
        if deskActive
            && (measuresMotion || type == .keyDown || type == .leftMouseDown || type == .rightMouseDown
                || type == .scrollWheel)
        {
            pauseDesk()
        }
        let code = UInt16(clamping: event.getIntegerValueField(.keyboardEventKeycode))
        if type == .keyDown && KeyMapping.isEmergency(code: code, flags: event.flags) {
            stop(reason: "已緊急停止遠端控制")
            return nil
        }
        if tap != nil && type == .keyDown && KeyMapping.isPointerLock(code: code, flags: event.flags) {
            if event.getIntegerValueField(.keyboardEventAutorepeat) == 0 {
                pointerLocked.toggle()
                onPointerLock?(pointerLocked, remote)
            }
            lockKeyHeld = true
            return nil
        }
        if lockKeyHeld && type == .keyUp && code == 37 {
            lockKeyHeld = false
            return nil
        }
        if measuresMotion && handoffBarrier.discards(event.timestamp) {
            routingStats.staleMoves &+= 1
            if let trace {
                trace.append(
                    PointerTraceEntry(
                        event: .stale, sample: sample(type, event), state: routerState, waitMicros: waitMicros))
            }
            return nil
        }
        if remote && type != .scrollWheel {
            flushScroll(completing: true)
            if tap == nil { return pass }
        }
        guard local != nil else { return pass }
        if !displayInventoryValid() {
            let wasRemote = remote
            stop(reason: "Mac 解析度已變更，請重新載入排列後再開始")
            return wasRemote ? nil : pass
        }
        if remote && (type == .otherMouseDown || type == .otherMouseUp) {
            // Not forwarded and not delivered to the Mac: the pointer is on Windows.
            notice("此滑鼠按鈕尚未支援，已略過；鍵鼠控制繼續")
            return nil
        }
        if measuresMotion {
            let result = routePointer(type, event)
            // While the Mac owns the pointer, report where it is with this very
            // event, so a cursor overlay need not wait for its next poll.
            if !remote, tap != nil { onMacPointer?(event.location) }
            return result
        }
        if !remote {
            trackLocalInput(type, code: code, flags: event.flags)
            return pass
        }
        if handleInputMethodGesture(type, code: code, event: event) { return nil }
        switch type {
        case .keyDown, .keyUp:
            sendKey(code, down: type == .keyDown)
            return nil
        case .flagsChanged:
            sendModifier(code, flags: event.flags)
            return nil
        case .leftMouseDown, .leftMouseUp, .rightMouseDown, .rightMouseUp:
            let left = type == .leftMouseDown || type == .leftMouseUp
            let down = type == .leftMouseDown || type == .rightMouseDown
            _ = transmit(["kind": "button", "button": left ? "left" : "right", "down": down])
            return nil
        case .scrollWheel:
            sendScroll(event)
            return nil
        default: return pass
        }
    }

    private func notice(_ message: String) {
        guard reportedNotices.insert(message).inserted else { return }
        onNotice?(message)
    }

    /// After CGWarpMouseCursorPosition, macOS ignores mouse movement for its local
    /// event suppression interval (0.25 s by default): the cursor stays frozen and
    /// the motion is lost. Re-associating mouse and cursor ends that interval at
    /// once. The 2026-11-26 hardware trace measured 256-389 ms frozen after every
    /// handoff before this call was added. Only call while the Mac owns the pointer.
    static func endWarpSuppression() {
        CGAssociateMouseAndMouseCursorPosition(1)
    }

    // MARK: - Tap lifecycle

    private func handleTapDisabled(_ type: CGEventType) {
        if let blocked = EnvironmentStop.current() {
            stop(reason: blocked.reason, disposition: blocked.disposition)
            return
        }
        if type == .tapDisabledByUserInput {
            stop(reason: "系統已停用輸入擷取；連線保留，請重新啟用鍵鼠控制", disposition: .pause)
            return
        }
        if !recoverTap() { stop(reason: "輸入擷取連續逾時；連線保留，請重新啟用鍵鼠控制", disposition: .pause) }
    }

    // MARK: - Pointer routing

    /// Asks the pure router for a decision, records it, then performs its effects.
    private func routePointer(_ type: CGEventType, _ event: CGEvent) -> Unmanaged<CGEvent>? {
        let pass = Unmanaged.passUnretained(event)
        routingStats.moves &+= 1
        guard let geometry else {
            stop(reason: "Mac 螢幕來源已失效，已恢復本機操作")
            return pass
        }
        let sample = sample(type, event)
        let before = routerState
        var state = before
        let flags = event.flags
        let now = DispatchTime.now().uptimeNanoseconds
        let outcome = PointerRouter.step(
            sample, state: &state, geometry: geometry, scale: &motionScale,
            gain: options.motion(tuning.pointer, dx: sample.dx, dy: sample.dy),
            admit: { crossing in
                guard !self.pointerLocked else { return false }
                guard case .toPeer(let location, let display) = crossing else { return true }
                let hold = EdgeCrossingGuard.hold(
                    self.crossing.settings, location: location, display: display, flags: flags,
                    fullScreen: { self.frontAppFills(display, now: now) })
                return self.crossing.admit(hold, at: now)
            }
        ) { [router] x, y, dx, dy in
            router?.step(x: x, y: y, dx: dx, dy: dy)
        }
        if !state.remote && !outcome.edge { crossing.leftEdge() }
        if outcome.held { routingStats.heldCrossings = crossing.heldPushes }
        point = state.point
        nativeSurfaceID = state.surfaceID
        if outcome.edge { routingStats.edges &+= 1 }
        if outcome.macDrag { routingStats.macDrags &+= 1 }
        // Appended before the effects so a failing effect is still on record.
        let traceIndex = trace.flatMap { recorder -> Int? in
            guard !recorder.isFull else { return nil }
            recorder.append(
                PointerTraceEntry(
                    event: .motion, sample: sample, state: before, decision: outcome.decision, waitMicros: waitMicros,
                    held: outcome.held ? true : nil))
            return recorder.entries.count - 1
        }
        switch outcome.decision {
        case .pass:
            return pass
        case .missingSource:
            routingStats.missingSource &+= 1
            return pass
        case .sourceLost:
            stop(reason: "Mac 螢幕來源已失效，已恢復本機操作")
            return pass
        case .routeFailed:
            stop(reason: "游標路由失敗，已恢復本機操作")
            return pass
        case .windows(let monitor, let x, let y, let entering):
            let started = entering ? DispatchTime.now().uptimeNanoseconds : 0
            if entering && !enterWindows(flags: event.flags) { return pass }
            let captured = entering ? DispatchTime.now().uptimeNanoseconds : 0
            let sent = transmit(["kind": "move", "monitor": monitor, "x": x, "y": y])
            if entering && sent {
                routingStats.recordEntry(
                    wait: eventWait, capture: captured - started,
                    send: DispatchTime.now().uptimeNanoseconds - captured)
            }
            return nil
        case .mac(_, let warp, let returning, let consume):
            let handoffStarted = returning ? DispatchTime.now().uptimeNanoseconds : nil
            if returning && !releaseWindows() { return nil }
            guard let warp else { return pass }
            // Position first, while the cursor is still detached and hidden. If the
            // cursor were re-associated before the warp, macOS would move it from
            // its old frozen location during the handoff and the warp would then
            // snap it back (measured: 194 and 419 points on 2026-11-26).
            guard CGWarpMouseCursorPosition(warp) == .success else {
                stop(reason: "Mac 游標定位失敗，已恢復本機操作")
                return nil
            }
            event.location = warp
            // Both Mac -> Mac and Windows -> Mac positioning must reject
            // queued positions from before this handoff. Fresh native
            // positions pass immediately; no timed lockout.
            let positioned = DispatchTime.now().uptimeNanoseconds
            handoffBarrier.positioned(at: positioned)
            if let traceIndex { trace?.setPositioned(positioned, at: traceIndex) }
            if returning && !restoreMacCursor() { return nil }
            Self.endWarpSuppression()
            if let handoffStarted {
                routingStats.recordReturn(nanoseconds: DispatchTime.now().uptimeNanoseconds - handoffStarted)
            }
            return consume ? nil : pass
        }
    }

    /// Mac -> Windows handoff. Returns false after stopping when the cursor cannot be captured.
    private func enterWindows(flags: CGEventFlags) -> Bool {
        if let error = cursorCapture.enter() {
            stop(reason: error + "；已停止遠端控制")
            return false
        }
        releaseLocalHeldInputs()
        remote = true
        foreground.start(now: DispatchTime.now().uptimeNanoseconds, active: NSRunningApplication.current.isActive)
        motionScale.reset()
        routingStats.windowsEntries &+= 1
        inputMethodGesture.reset(flags: flags)
        onOwnership?(true)
        return true
    }

    /// Windows -> Mac handoff, first half: Windows releases everything it holds.
    /// Returns false when the release could not be sent; control is already stopped then.
    private func releaseWindows() -> Bool {
        guard transmit(["kind": "release_all", "returning_to_mac": true]) else { return false }
        remote = false
        remoteModifiers.removeAll()
        remoteKeys.removeAll()
        inputMethodGesture.reset()
        motionScale.reset()
        scrollDelivery.reset()
        return true
    }

    /// Windows -> Mac handoff, second half, after the cursor is positioned:
    /// re-associate, show the cursor and give the foreground back. Returns false
    /// when the cursor could not be restored; control is already stopped then.
    private func restoreMacCursor() -> Bool {
        if let error = cursorCapture.restore() {
            stop(reason: error)
            return false
        }
        routingStats.macReturns &+= 1
        onOwnership?(false)
        return true
    }

    // MARK: - Keyboard and buttons

    /// While the Mac owns input, remember what is held so a handoff can release it locally.
    private func trackLocalInput(_ type: CGEventType, code: UInt16, flags: CGEventFlags) {
        if type == .keyDown { localKeys.insert(code) }
        if type == .keyUp { localKeys.remove(code) }
        if type == .flagsChanged, let flag = KeyMapping.modifierFlag(code) {
            if flags.contains(flag) && !localKeys.contains(code) {
                localKeys.insert(code)
            } else {
                localKeys.remove(code)
            }
        }
        if type == .leftMouseDown { localButtons.insert("left") }
        if type == .rightMouseDown { localButtons.insert("right") }
        if type == .leftMouseUp { localButtons.remove("left") }
        if type == .rightMouseUp { localButtons.remove("right") }
    }

    /// Returns true when the input-method gesture consumed the event.
    private func handleInputMethodGesture(_ type: CGEventType, code: UInt16, event: CGEvent) -> Bool {
        let gesture = inputMethodGesture.handle(
            type: type, code: code, flags: event.flags,
            repeated: event.getIntegerValueField(.keyboardEventAutorepeat) != 0,
            otherKeysHeld: !remoteModifiers.isEmpty || !remoteKeys.isEmpty, mode: inputMethodShortcut,
            timestamp: event.timestamp)
        switch gesture {
        case .switchMethod:
            _ = sendKeyChord(inputMethodShortcut.virtualKeys)
            return true
        case .capsLock:
            _ = sendKeyChord([20])
            return true
        case .consume: return true
        case .unhandled: return false
        }
    }

    private func sendKey(_ code: UInt16, down: Bool) {
        guard let vk = KeyMapping.virtualKey(options.mapped(code)) else {
            // Ignore both down and up so nothing is left held on either computer.
            notice("此按鍵尚未支援（鍵碼 \(code)），已略過；鍵鼠控制繼續")
            return
        }
        if down { remoteKeys.insert(code) } else { remoteKeys.remove(code) }
        _ = transmit(["kind": "key", "vk": vk, "down": down])
    }

    private func sendModifier(_ code: UInt16, flags: CGEventFlags) {
        guard KeyMapping.modifierFlag(code) != nil else {
            notice("此修飾鍵尚未支援（鍵碼 \(code)），已略過；鍵鼠控制繼續")
            return
        }
        guard let change = options.modifierChange(code, flags: flags, held: &remoteModifiers) else { return }
        _ = transmit(["kind": "key", "vk": change.vk, "down": change.down])
    }

    // MARK: - Scroll

    private func sendScroll(_ event: CGEvent) {
        let continuous = event.getIntegerValueField(.scrollWheelEventIsContinuous) != 0
        if !continuous {
            flushScroll(completing: true)
            if tap == nil { return }
        }
        var x: Int64 = 0
        var y: Int64 = 0
        for (lineField, pointField, horizontal) in [
            (CGEventField.scrollWheelEventDeltaAxis1, CGEventField.scrollWheelEventPointDeltaAxis1, false),
            (.scrollWheelEventDeltaAxis2, .scrollWheelEventPointDeltaAxis2, true),
        ] {
            let delta = motionScale.scroll(
                horizontal: horizontal, continuous: continuous,
                points: Double(event.getIntegerValueField(pointField)),
                lines: event.getIntegerValueField(lineField), gain: options.invert ? -tuning.scroll : tuning.scroll)
            if continuous {
                if horizontal { x = delta } else { y = delta }
            } else if delta != 0 && !transmit(["kind": "scroll", "horizontal": horizontal, "delta": delta]) {
                return
            }
        }
        if continuous {
            scrollDelivery.append(x: x, y: y, at: ProcessInfo.processInfo.systemUptime)
            if scrollDelivery.pending && scrollTimer == nil {
                let timer = Timer(timeInterval: 0.008, repeats: true) { [weak self] _ in self?.flushScroll() }
                scrollTimer = timer
                RunLoop.main.add(timer, forMode: .common)
            }
        }
    }

    private func flushScroll(completing: Bool = false) {
        defer {
            if !scrollDelivery.pending {
                scrollTimer?.invalidate()
                scrollTimer = nil
            }
        }
        guard scrollDelivery.pending || completing else { return }
        guard remote, tap != nil else {
            scrollDelivery.reset()
            return
        }
        if IsSecureEventInputEnabled() {
            stop(reason: EnvironmentStop.secureInput.reason, disposition: .pause)
            return
        }
        let delta = scrollDelivery.drain(
            at: ProcessInfo.processInfo.systemUptime + (completing ? ContinuousScrollDelivery.duration : 0))
        // At an ordering barrier, never leave an extreme burst queued for the
        // next window/monitor. Deliver only the protocol-bounded current delta.
        if completing { scrollDelivery.reset() }
        if delta.y != 0 && !transmit(["kind": "scroll", "horizontal": false, "delta": delta.y]) { return }
        if delta.x != 0 { _ = transmit(["kind": "scroll", "horizontal": true, "delta": delta.x]) }
    }
    private func recoverTap() -> Bool {
        stopDesk()
        guard let tap,
            recoveryBudget.allow(
                at: ProcessInfo.processInfo.systemUptime, trusted: AXIsProcessTrusted(),
                secure: IsSecureEventInputEnabled())
        else { return false }
        var recoveryPositioned: UInt64?
        // A paused tap may have missed key-up. Release Windows before re-arming,
        // restore the cursor, and resume from a safe point inside the main Mac.
        if remote {
            guard send?(["kind": "release_all", "returning_to_mac": true]) == true else { return false }
            remote = false
            remoteKeys.removeAll()
            remoteModifiers.removeAll()
            guard cursorCapture.restore() == nil else { return false }
            let bounds = CGDisplayBounds(CGMainDisplayID())
            guard CGWarpMouseCursorPosition(CGPoint(x: bounds.midX, y: bounds.midY)) == .success else { return false }
            Self.endWarpSuppression()
            recoveryPositioned = DispatchTime.now().uptimeNanoseconds
            handoffBarrier.positioned(at: recoveryPositioned!)
            onOwnership?(false)
        }
        releaseLocalHeldInputs()
        inputMethodGesture.reset()
        motionScale.reset()
        scrollDelivery.reset()
        nativeSurfaceID = nil
        traceReset("tap-recovery", scaleReset: true, positionedAt: recoveryPositioned)
        CGEvent.tapEnable(tap: tap, enable: true)
        guard CGEvent.tapIsEnabled(tap: tap) else { return false }
        routingStats.tapRecoveries &+= 1
        onRecovery?("桌面切換／輸入擷取暫停已復原；共享連線保留")
        return true
    }
    private func sendKeyChord(_ keys: [UInt32]) -> Bool {
        // Gesture refuses mapping while physical keys are held; do not release
        // somebody's held Shift/Control/Command when sending a synthetic chord.
        for key in keys { if !transmit(["kind": "key", "vk": key, "down": true]) { return false } }
        for key in keys.reversed() { if !transmit(["kind": "key", "vk": key, "down": false]) { return false } }
        return true
    }
    enum ControlError: LocalizedError {
        case message(String)
        var errorDescription: String? {
            if case .message(let value) = self { return value }
            return nil
        }
    }
}

extension RemoteInputController {
    func startDesk(_ session: SessionBridge, status: @escaping (String?) -> Void) {
        guard tap != nil, deskSession == nil, !IsSecureEventInputEnabled(), AXIsProcessTrusted() else {
            return
        }
        let edges = DeskEdge.edges(blocks, monitors: monitors, surfaces: Set(macSurfaces.keys))
        guard !edges.isEmpty, session.deskCommand(1, edges.map { $0.wire }) else {
            status("無法啟用，請檢查螢幕是否相接。")
            deskStatus = status
            return
        }
        deskSession = session
        deskEdges = edges
        deskInput.tag = injectionTag
        deskStatus = status
        status("請在 Windows 點選雙向鍵鼠視窗確認")
        let timer = Timer(timeInterval: 1.0 / 120, repeats: true) { [weak self] _ in self?.drainDesk() }
        deskTimer = timer
        RunLoop.main.add(timer, forMode: .common)
    }

    func stopDesk() {
        deskAccepted = false
        deskTimer?.invalidate()
        deskTimer = nil
        deskActive = false
        deskInput.finish()
        deskSession?.deskCommand(0)
        deskSession = nil
        deskEdges = []
        deskStatus?(nil)
        deskStatus = nil
    }

    private func pauseDesk(_ landing: [Any]? = nil) {
        deskInput.finish()
        deskActive = false
        guard deskSession?.deskCommand(2, landing) == true else {
            stopDesk()
            return
        }
        deskStatus?("雙向鍵鼠已就緒，從 Windows 藍邊進入")
    }

    private func deskMove(_ position: CGPoint, _ block: AppState.Block) {
        guard let rect = macSurfaces[block.id] else {
            stopDesk()
            return
        }
        point = position
        nativeSurfaceID = block.id
        let native = NativeSurfaceMapping.nativePoint(position, block: block, bounds: rect)
        deskInput.move(to: native)
        onMacPointer?(native)
    }

    private func drainDesk() {
        guard let deskSession, tap != nil else {
            stopDesk()
            return
        }
        let count = deskSession.readDesk(into: &deskBuffer)
        guard count >= 0 && count <= 256 else {
            stopDesk()
            return
        }
        guard count > 0 else { return }
        guard displayInventoryValid(), !IsSecureEventInputEnabled(), AXIsProcessTrusted() else {
            stopDesk()
            return
        }
        for index in 0..<count {
            let i = index * 3
            let kind = Int(deskBuffer[i])
            let a = Int(deskBuffer[i + 1])
            let b = Int(deskBuffer[i + 2])
            guard self.deskSession != nil else {
                stopDesk()
                return
            }
            switch kind {
            case 7:
                stopDesk()
                return
            case 0, 6:
                if kind == 6 { deskAccepted = true }
                deskInput.finish()
                deskActive = false
                deskStatus?("雙向鍵鼠已就緒，從 Windows 藍邊進入")
            case 5:
                guard deskEdges.indices.contains(a), let entry = deskEdges[a].entry(Int64(b)) else {
                    stopDesk()
                    return
                }
                guard localKeys.isEmpty, localButtons.isEmpty, remoteKeys.isEmpty, remoteModifiers.isEmpty else {
                    pauseDesk()
                    continue
                }
                if remote && !(releaseWindows() && restoreMacCursor()) { return }
                deskActive = true
                deskStatus?("Windows 正在控制 Mac，按 Esc 返回")
                deskMove(entry, deskEdges[a].target)
            case 1 where deskActive:
                guard let step = router?.step(x: Int64(point.x), y: Int64(point.y), dx: Int64(a), dy: Int64(b)),
                    let block = blocks.first(where: { $0.id == step.id })
                else {
                    stopDesk()
                    return
                }
                if let m = monitors[step.id] {
                    if deskInput.dragging { continue }
                    let x = max(10, min(m.width - 11, step.localX * m.width / block.width))
                    let y = max(10, min(m.height - 11, step.localY * m.height / block.height))
                    pauseDesk([step.id, x, y])
                } else {
                    deskMove(CGPoint(x: Double(step.x), y: Double(step.y)), block)
                }
            case 2...4 where deskActive: deskInput.apply([kind, a, b])
            default: break
            }
        }
    }
}

extension RemoteInputController {
    var deskGranted: Bool { deskSession != nil && deskAccepted }
    func capturePointer(peer: String, layout: String) -> ModePointer? {
        guard tap != nil, let location = remote ? point : CGEvent(source: nil)?.location else { return nil }
        return ModePointer.capture(
            blocks: blocks, surfaces: macSurfaces, remote: remote, location: location, peer: peer, layout: layout)
    }
    func restorePointer(_ saved: ModePointer) {
        guard tap != nil, !remote, let block = blocks.first(where: { $0.id == saved.id }),
            displayInventoryValid(force: true)
        else { return }
        if let bounds = macSurfaces[saved.id] {
            let target = NativeSurfaceMapping.nativePoint(saved.position, block: block, bounds: bounds)
            guard CGWarpMouseCursorPosition(target) == .success else { return }
            Self.endWarpSuppression()
            nativeSurfaceID = saved.id
            onMacPointer?(target)
        } else if let m = monitors[saved.id] {
            let target = NativeSurfaceMapping.nativePoint(
                saved.position, block: block,
                bounds: CGRect(x: 0, y: 0, width: Double(m.width), height: Double(m.height)))
            guard enterWindows(flags: []),
                transmit([
                    "kind": "move", "monitor": saved.id, "x": Int64(target.x.rounded()), "y": Int64(target.y.rounded()),
                ])
            else { return }
            nativeSurfaceID = nil
        } else {
            return
        }
        point = saved.position
    }
}

/// Activation is asynchronous: right after the handoff asks for the foreground, the app can
/// still read as inactive for a few hundred milliseconds. Hardware run 2026-12-23: the next
/// availability check (every 0.2 s) took that for a takeover, paused control and handed the
/// foreground back. Only a loss after the foreground was held, or no foreground within the
/// grace period, pauses control.
struct ForegroundWatch {
    enum Loss { case lost, neverGained }
    static let grace: UInt64 = 1_500_000_000
    private var since: UInt64?
    private var held = false

    mutating func start(now: UInt64, active: Bool) {
        since = now
        held = active
    }
    mutating func check(now: UInt64, active: Bool) -> Loss? {
        guard let since else { return active ? nil : .lost }
        if active {
            held = true
            return nil
        }
        if held { return .lost }
        return now &- since > Self.grace ? .neverGained : nil
    }
}

/// Why control must stop because of the Mac's input environment.
/// Secure input (a password field, or a terminal's secure keyboard entry, which some terminals
/// turn on by themselves for a moment) hides keys from the event tap. Stopping control removes
/// the tap and releases Windows, so the connection can stay: control pauses. Revoked
/// accessibility permission still ends the connection.
struct EnvironmentStop: Equatable {
    let reason: String
    let disposition: InputStopDisposition

    static let secureInput = Self(
        reason: "Mac 啟用了安全輸入（密碼欄位或終端機的安全鍵盤輸入）；連線保留，可重新啟用鍵鼠控制", disposition: .pause)
    static let permissionRevoked = Self(reason: "鍵鼠控制權限已撤銷，已恢復本機操作", disposition: .disconnect)

    static func evaluate(trusted: Bool, secure: Bool) -> Self? {
        if !trusted { return permissionRevoked }
        return secure ? secureInput : nil
    }
    static func current() -> Self? { evaluate(trusted: AXIsProcessTrusted(), secure: IsSecureEventInputEnabled()) }
}

// MARK: - Windows's own mouse and keyboard

extension RemoteInputController {
    /// Applies input from Windows's own devices (shared.rs) as if it came from this Mac's: the
    /// same routing decides whether it moves the Mac pointer or goes on to Windows.
    func applyShared(_ events: [[Int]]) {
        guard tap != nil else { return }
        for event in events where event.count == 3 {
            switch event[0] {
            case 1: sharedMove(dx: event[1], dy: event[2])
            case 2: sharedButton(right: event[1] != 0, down: event[2] != 0)
            case 3: sharedKey(vk: event[1], down: event[2] != 0)
            case 4: sharedScroll(horizontal: event[1] != 0, delta: event[2])
            default: break
            }
            if tap == nil { break }
        }
    }

    /// Releases what Windows's devices hold on this Mac, after sharing ends.
    func endShared() {
        for code in sharedKeys {
            guard let up = CGEvent(keyboardEventSource: nil, virtualKey: code, keyDown: false) else { continue }
            if KeyMapping.modifierFlag(code) != nil { up.type = .flagsChanged }
            up.flags = []
            post(up)
        }
        let location = CGEvent(source: nil)?.location ?? .zero
        for right in sharedButtons {
            post(
                CGEvent(
                    mouseEventSource: nil, mouseType: right ? .rightMouseUp : .leftMouseUp,
                    mouseCursorPosition: location, mouseButton: right ? .right : .left))
        }
        sharedKeys.removeAll()
        sharedButtons.removeAll()
        sharedScroll = (0, 0)
        sharedCarry = (0, 0)
    }

    private var sharedFlags: CGEventFlags {
        sharedKeys.reduce(into: CGEventFlags()) { result, code in
            if let flag = KeyMapping.modifierFlag(code) { result.insert(flag) }
        }
    }

    private func post(_ event: CGEvent?) {
        event?.setIntegerValueField(.eventSourceUserData, value: injectionTag)
        event?.post(tap: .cghidEventTap)
    }

    /// Runs the event through the tap's own routing; what the Mac keeps is posted.
    private func deliver(_ type: CGEventType, _ event: CGEvent?) {
        guard let event else { return }
        event.flags = sharedFlags
        guard process(type, event) != nil else { return }
        post(event)
    }

    private func sharedMove(dx: Int, dy: Int) {
        let here = CGEvent(source: nil)?.location ?? point
        // On the Mac's screens the trackpad gets no extra gain, so neither does the mouse; on
        // Windows the routing adds the pointer speed to both alike.
        let gain = sharedGain * Self.sharedAcceleration(dx: dx, dy: dy)
        var target = CGPoint(x: here.x + CGFloat(dx) * gain, y: here.y + CGFloat(dy) * gain)
        // Like a real mouse, the pointer stops at the edge of the Mac's screens; the routing
        // still sees the push in the motion fields and crosses to Windows where the layout allows.
        var count: UInt32 = 0
        if CGGetDisplaysWithPoint(target, 0, nil, &count) != .success || count == 0 {
            var display: CGDirectDisplayID = 0
            if CGGetDisplaysWithPoint(here, 1, &display, &count) == .success, count > 0 {
                let bounds = CGDisplayBounds(display)
                target.x = min(max(target.x, bounds.minX), bounds.maxX - 1)
                target.y = min(max(target.y, bounds.minY), bounds.maxY - 1)
            } else {
                target = here
            }
        }
        let type: CGEventType =
            sharedButtons.contains(false)
            ? .leftMouseDragged : sharedButtons.contains(true) ? .rightMouseDragged : .mouseMoved
        let event = CGEvent(
            mouseEventSource: nil, mouseType: type, mouseCursorPosition: target,
            mouseButton: type == .rightMouseDragged ? .right : .left)
        // The routing applies the speed setting itself; it gets the scaled motion in whole
        // points, and slow motion below one point is carried over rather than lost.
        let (motionX, carryX) = Self.wholePoints(Double(dx) * gain + sharedCarry.x)
        let (motionY, carryY) = Self.wholePoints(Double(dy) * gain + sharedCarry.y)
        sharedCarry = (carryX, carryY)
        event?.setIntegerValueField(.mouseEventDeltaX, value: motionX)
        event?.setIntegerValueField(.mouseEventDeltaY, value: motionY)
        deliver(type, event)
    }

    static func wholePoints(_ value: Double) -> (Int64, Double) {
        let whole = value.rounded(.towardZero)
        return (Int64(whole), value - whole)
    }

    /// Raw mouse counts arrive about every 4 ms. Slow motion is scaled down for precision and
    /// fast motion up, like Windows's "enhance pointer precision": 0.6 at rest to 2.5 at speed.
    static func sharedAcceleration(dx: Int, dy: Int) -> Double {
        let speed = (Double(dx * dx + dy * dy)).squareRoot()
        return min(2.5, 0.6 + speed * 0.05)
    }

    private func sharedButton(right: Bool, down: Bool) {
        if down { sharedButtons.insert(right) } else if sharedButtons.remove(right) == nil { return }
        let type: CGEventType =
            right ? (down ? .rightMouseDown : .rightMouseUp) : (down ? .leftMouseDown : .leftMouseUp)
        let location = CGEvent(source: nil)?.location ?? point
        deliver(
            type,
            CGEvent(
                mouseEventSource: nil, mouseType: type, mouseCursorPosition: location,
                mouseButton: right ? .right : .left))
    }

    private func sharedKey(vk: Int, down: Bool) {
        guard let raw = UInt32(exactly: vk), let key = ReverseInput.key(raw) else { return }
        let code = options.macKey(fromWindows: key)
        if down { sharedKeys.insert(code) } else if sharedKeys.remove(code) == nil { return }
        guard let event = CGEvent(keyboardEventSource: nil, virtualKey: code, keyDown: down) else { return }
        if KeyMapping.modifierFlag(code) != nil {
            event.type = .flagsChanged
            deliver(.flagsChanged, event)
        } else {
            deliver(down ? .keyDown : .keyUp, event)
        }
    }

    /// Windows reports 120 a wheel notch; one notch scrolls three lines, as on Windows.
    private func sharedScroll(horizontal: Bool, delta: Int) {
        let total = (horizontal ? sharedScroll.horizontal : sharedScroll.vertical) + delta * 3
        let lines = total / 120
        if horizontal {
            sharedScroll.horizontal = total - lines * 120
        } else {
            sharedScroll.vertical = total - lines * 120
        }
        guard lines != 0 else { return }
        let amount = Int32(clamping: lines)
        deliver(
            .scrollWheel,
            CGEvent(
                scrollWheelEvent2Source: nil, units: .line, wheelCount: 2, wheel1: horizontal ? 0 : amount,
                wheel2: horizontal ? amount : 0, wheel3: 0))
    }
}
