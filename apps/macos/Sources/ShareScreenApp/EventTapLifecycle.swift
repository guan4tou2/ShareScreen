import AppKit
import Carbon
import CoreGraphics

// CGEventTap creation, restart and teardown; secure input, display inventory and the
// foreground lease that decide whether control may run.
extension RemoteInputController {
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
    func physicalInventoryValid() -> Bool {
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
    func displayInventoryValid(force: Bool = false) -> Bool {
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
    func frontAppFills(_ display: CGRect, now: UInt64) -> Bool {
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

    // MARK: - Tap lifecycle

    func handleTapDisabled(_ type: CGEventType) {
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

    func recoverTap() -> Bool {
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
