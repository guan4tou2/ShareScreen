import AppKit

/// Applies authenticated, bounded events on the main run loop only during a one-time grant.
final class ReverseInput {
    var tag: Int64?
    var dragging: Bool { !buttons.isEmpty }
    private var buttons = Set<Int>()
    private var inputSource = RemoteInputSource()
    private var keys = Set<UInt16>()
    private var point = CGPoint.zero
    private var target = CGRect.zero
    private var globalStop: Any?
    private var localStop: Any?
    private var timer: Timer?
    /// When remote input was last applied; nil after a release.
    private var lastInput: Date?
    /// Remote input arrived in the last three seconds, so the other computer controls this one now.
    var active: Bool { lastInput.map { Date().timeIntervalSince($0) < 3 } ?? false }
    private static let mapping = Dictionary(
        KeyMapping.virtualKeys.map { ($1, $0) }, uniquingKeysWith: { min($0, $1) })

    static func key(_ code: UInt32) -> UInt16? {
        switch code {
        case 16: return 56
        case 17: return 59
        case 18: return 58
        default: return mapping[code]
        }
    }

    private var flags: CGEventFlags {
        keys.reduce(into: CGEventFlags()) { result, code in
            if let flag = KeyMapping.modifierFlag(code) { result.insert(flag) }
        }
    }

    func start(_ session: SessionBridge, bounds: CGRect, source: (() -> [[Int]])? = nil, stop: @escaping () -> Void)
        -> Bool
    {
        finish()
        target = bounds
        point = bounds.origin
        let emergency: (NSEvent) -> Bool = { event in
            event.keyCode == 53 && event.modifierFlags.contains([.control, .option])
        }
        globalStop = NSEvent.addGlobalMonitorForEvents(matching: .keyDown) { event in
            if emergency(event) { stop() }
        }
        localStop = NSEvent.addLocalMonitorForEvents(matching: .keyDown) { event in
            if emergency(event) {
                stop()
                return nil
            }
            return event
        }
        guard globalStop != nil && localStop != nil else {
            finish()
            return false
        }
        let timer = Timer(timeInterval: 1.0 / 120, repeats: true) { [weak self, weak session] _ in
            guard let self, let session else { return }
            guard CGDisplayBounds(CGMainDisplayID()) == self.target else {
                stop()
                return
            }
            for event in source?() ?? session.receivedEvents() { self.apply(event) }
        }
        RunLoop.main.add(timer, forMode: .common)
        self.timer = timer
        return true
    }

    private func post(_ event: CGEvent?) {
        if let tag { event?.setIntegerValueField(.eventSourceUserData, value: tag) }
        event?.flags = flags
        event?.post(tap: .cghidEventTap)
    }

    private func mouse(_ type: CGEventType, _ right: Bool) {
        post(
            CGEvent(
                mouseEventSource: nil, mouseType: type, mouseCursorPosition: point,
                mouseButton: right ? .right : .left))
    }

    func move(to location: CGPoint) {
        point = location
        if buttons.contains(0) {
            mouse(.leftMouseDragged, false)
        } else if buttons.contains(1) {
            mouse(.rightMouseDragged, true)
        } else {
            mouse(.mouseMoved, false)
        }
    }

    func apply(_ event: [Int]) {
        guard event.count == 3 else { return }
        let a = event[1]
        let b = event[2]
        if event[0] != 3 { inputSource.cancelTap() }
        lastInput = event[0] == 0 ? nil : Date()
        switch event[0] {
        case 0: release()
        case 1:
            guard a >= 0 && b >= 0 && a < Int(target.width) && b < Int(target.height) else { return }
            point = CGPoint(x: target.minX + CGFloat(a), y: target.minY + CGFloat(b))
            move(to: point)
        case 2:
            if b != 0 { buttons.insert(a) } else if buttons.remove(a) == nil { return }
            if a == 0 {
                mouse(b != 0 ? .leftMouseDown : .leftMouseUp, false)
            } else {
                mouse(b != 0 ? .rightMouseDown : .rightMouseUp, true)
            }
        case 3:
            guard let vk = UInt32(exactly: a), let code = Self.key(vk) else { return }
            if inputSource.handle(code, down: b != 0, held: keys, toggle: RemoteInputSource.toggle) { return }
            if b != 0 { keys.insert(code) } else if keys.remove(code) == nil { return }
            post(CGEvent(keyboardEventSource: nil, virtualKey: code, keyDown: b != 0))
        case 4:
            let delta = Int32(clamping: b / 3)
            post(
                CGEvent(
                    scrollWheelEvent2Source: nil, units: .pixel, wheelCount: 2,
                    wheel1: a == 0 ? delta : 0, wheel2: a != 0 ? delta : 0, wheel3: 0))
        default: break
        }
    }

    private func release() {
        inputSource = RemoteInputSource()
        let held = keys
        keys.removeAll()
        for key in held { post(CGEvent(keyboardEventSource: nil, virtualKey: key, keyDown: false)) }
        if buttons.contains(0) { mouse(.leftMouseUp, false) }
        if buttons.contains(1) { mouse(.rightMouseUp, true) }
        buttons.removeAll()
    }

    func finish() {
        timer?.invalidate()
        timer = nil
        lastInput = nil
        if let globalStop { NSEvent.removeMonitor(globalStop) }
        if let localStop { NSEvent.removeMonitor(localStop) }
        globalStop = nil
        localStop = nil
        release()
    }
    deinit { finish() }
}

extension AppState {
    func allowWindowsControl() {
        guard connectionState == .connected, sessionRoles?.send_input == true,
            let peer = routeFingerprint, peer == expectedFingerprint, peer.count == 64,
            !controlling, !switchingMode, videoPhase != .active, !checkingLink,
            AXIsProcessTrusted()
        else { return }
        let address = attemptedAddress
        guard !address.isEmpty else { return }
        disconnect()
        reverseRequested = true
        routeFingerprint = peer
        attemptedAddress = address
        connectionState = .connecting
        connectionMessage = "正在等待 Windows 開啟控制視窗…"
        // Allow the old transport to release its session slot first.
        let timer = Timer(timeInterval: 0.75, repeats: false) { [weak self] _ in
            guard let self, self.reverseRequested else { return }
            let bounds = CGDisplayBounds(CGMainDisplayID())
            guard AXIsProcessTrusted(), self.expectedFingerprint == peer,
                self.session.receive(address: address, peer: peer, bounds: bounds),
                self.reverseInput.start(self.session, bounds: bounds, stop: { [weak self] in self?.disconnect() })
            else {
                self.disconnect()
                self.connectionMessage = "無法開始接收，請核對權限與配對"
                return
            }
            let poll = Timer(timeInterval: 0.2, repeats: true) { [weak self] _ in self?.pollConnection() }
            self.statusTimer = poll
            RunLoop.main.add(poll, forMode: .common)
        }
        statusTimer = timer
        RunLoop.main.add(timer, forMode: .common)
    }

    func updateReverseConnection(_ snapshot: SessionSnapshot) {
        if snapshot.connectionPhase == .connecting { return }
        guard snapshot.connectionPhase == .connected, snapshot.roles?.receive_input == true,
            snapshot.peer_fingerprint == routeFingerprint, AXIsProcessTrusted()
        else {
            disconnect()
            connectionMessage = "\(peerName)的控制已結束。若無法啟動，請確認兩端版本相同並已開始一般共享。"
            return
        }
        if let mismatch = VersionPolicy.mismatch(peer: snapshot.peer_app_version) {
            disconnect()
            connectionMessage = mismatch
            return
        }
        if connectionState != .connected {
            connectionState = .connected
            sessionRoles = snapshot.roles
            peerAppVersion = snapshot.peer_app_version
            peerPlatform = snapshot.peer_platform
            connectionMessage = "已允許\(peerName)控制本機主螢幕，僅限本次連線"
        }
    }
}
