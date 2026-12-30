import AppKit
import Carbon
import CoreGraphics

// The Mac's own pointer, keys and scroll: routed to this Mac or sent to the peer.
extension RemoteInputController {
    // MARK: - Event dispatch

    /// Entry point of the event tap. Order matters: tap health, our own injected
    /// events, secure input and the emergency key are checked before any routing.
    func process(_ type: CGEventType, _ event: CGEvent) -> Unmanaged<CGEvent>? {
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
        let code = UInt16(clamping: event.getIntegerValueField(.keyboardEventKeycode))
        if type == .keyDown && KeyMapping.isEmergency(code: code, flags: event.flags) {
            stop(reason: Self.emergencyReason)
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
        if (type == .keyDown || type == .keyUp) && code == FilePasteGate.vKey && swallowingPasteKey {
            if type == .keyUp { swallowingPasteKey = false }
            return nil
        }
        if type == .keyDown && event.getIntegerValueField(.keyboardEventAutorepeat) == 0
            && (remote
                ? FilePasteGate.isWindowsPaste(code: code, heldOnWindows: Set(remoteModifiers.map(options.mapped)))
                : FilePasteGate.isMacPaste(code: code, flags: event.flags)),
            onFilePaste?(remote) == true
        {
            swallowingPasteKey = true
            return nil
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

    func notice(_ message: String) {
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

    // MARK: - Pointer routing

    /// Asks the pure router for a decision, records it, then performs its effects.
    func routePointer(_ type: CGEventType, _ event: CGEvent) -> Unmanaged<CGEvent>? {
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
            if returning {
                // Never draw inside the tap callback.
                let landing = warp
                DispatchQueue.main.async { [weak self] in self?.onReturnToMac?(landing) }
            }
            Self.endWarpSuppression()
            if let handoffStarted {
                routingStats.recordReturn(nanoseconds: DispatchTime.now().uptimeNanoseconds - handoffStarted)
            }
            return consume ? nil : pass
        }
    }

    /// Mac -> Windows handoff. Returns false after stopping when the cursor cannot be captured.
    func enterWindows(flags: CGEventFlags) -> Bool {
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
    func releaseWindows() -> Bool {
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
    func restoreMacCursor() -> Bool {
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
    func trackLocalInput(_ type: CGEventType, code: UInt16, flags: CGEventFlags) {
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
    func handleInputMethodGesture(_ type: CGEventType, code: UInt16, event: CGEvent) -> Bool {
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

    func sendKey(_ code: UInt16, down: Bool) {
        guard let vk = KeyMapping.virtualKey(options.mapped(code)) else {
            // Ignore both down and up so nothing is left held on either computer.
            notice("此按鍵尚未支援（鍵碼 \(code)），已略過；鍵鼠控制繼續")
            return
        }
        if down { remoteKeys.insert(code) } else { remoteKeys.remove(code) }
        _ = transmit(["kind": "key", "vk": vk, "down": down])
    }

    func sendModifier(_ code: UInt16, flags: CGEventFlags) {
        guard KeyMapping.modifierFlag(code) != nil else {
            notice("此修飾鍵尚未支援（鍵碼 \(code)），已略過；鍵鼠控制繼續")
            return
        }
        guard let change = options.modifierChange(code, flags: flags, held: &remoteModifiers) else { return }
        _ = transmit(["kind": "key", "vk": change.vk, "down": change.down])
    }

    // MARK: - Scroll

    func sendScroll(_ event: CGEvent) {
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

    func flushScroll(completing: Bool = false) {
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
    /// Pastes on this Mac once files from Windows are on its clipboard: ⌘V, marked as ours.
    /// False when the pointer has gone to Windows or control stopped; nothing is pasted then.
    func pasteOnMac() -> Bool {
        guard tap != nil, !remote else { return false }
        for down in [true, false] {
            guard let key = CGEvent(keyboardEventSource: nil, virtualKey: FilePasteGate.vKey, keyDown: down)
            else { return false }
            key.flags = .maskCommand
            key.setIntegerValueField(.eventSourceUserData, value: injectionTag)
            key.post(tap: .cghidEventTap)
        }
        return true
    }
    /// Pastes on Windows once its clipboard holds this Mac's files: V while Ctrl is still held
    /// there, otherwise a whole Ctrl+V. False when the pointer left Windows or control stopped.
    func pasteOnWindows() -> Bool {
        guard tap != nil, remote, let v = KeyMapping.virtualKey(FilePasteGate.vKey),
            let ctrl = KeyMapping.virtualKey(59)
        else { return false }
        if Set(remoteModifiers.map(options.mapped)).isDisjoint(with: [59, 62]) {
            return sendKeyChord([ctrl, v])
        }
        return transmit(["kind": "key", "vk": v, "down": true]) && transmit(["kind": "key", "vk": v, "down": false])
    }
    func sendKeyChord(_ keys: [UInt32]) -> Bool {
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
