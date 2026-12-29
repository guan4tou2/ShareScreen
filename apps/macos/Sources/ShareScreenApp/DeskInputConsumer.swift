import AppKit
import Carbon
import CoreGraphics

// Input that arrives from the peer: the Windows desk (DeskEvent), the pointer kept across a
// mode switch, and Windows's own mouse and keyboard applied on this Mac.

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

    func pauseDesk(_ landing: [Any]? = nil) {
        deskInput.finish()
        deskActive = false
        guard deskSession?.deskCommand(2, landing) == true else {
            stopDesk()
            return
        }
        deskStatus?("雙向鍵鼠已就緒，從 Windows 藍邊進入")
    }

    func deskMove(_ position: CGPoint, _ block: AppState.Block) {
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

    func drainDesk() {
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

    var sharedFlags: CGEventFlags {
        sharedKeys.reduce(into: CGEventFlags()) { result, code in
            if let flag = KeyMapping.modifierFlag(code) { result.insert(flag) }
        }
    }

    func post(_ event: CGEvent?) {
        event?.setIntegerValueField(.eventSourceUserData, value: injectionTag)
        event?.post(tap: .cghidEventTap)
    }

    /// Runs the event through the tap's own routing; what the Mac keeps is posted.
    func deliver(_ type: CGEventType, _ event: CGEvent?) {
        guard let event else { return }
        event.flags = sharedFlags
        guard process(type, event) != nil else { return }
        post(event)
    }

    func sharedMove(dx: Int, dy: Int) {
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

    func sharedButton(right: Bool, down: Bool) {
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

    func sharedKey(vk: Int, down: Bool) {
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
    func sharedScroll(horizontal: Bool, delta: Int) {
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
