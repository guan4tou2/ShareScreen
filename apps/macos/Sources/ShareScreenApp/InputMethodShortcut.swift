import CoreGraphics

enum InputMethodShortcut: String, CaseIterable, Identifiable {
    case shift, controlSpace, windowsSpace, original
    var id: String { rawValue }
    var title: String {
        switch self {
        case .shift: return "Shift（微軟注音：中／英文）"
        case .controlSpace: return "Ctrl＋空白（依 Windows 輸入法設定）"
        case .windowsSpace: return "Win＋空白（切換鍵盤／語言）"
        case .original: return "原始按鍵（Caps Lock 保留大寫鎖定）"
        }
    }
    var virtualKeys: [UInt32] {
        switch self {
        case .shift: return [160]
        case .controlSpace: return [162, 32]
        case .windowsSpace: return [91, 32]
        case .original: return []
        }
    }
}

/// Normalize keyDown/keyUp and modifier events without recording typed text.
/// Fn+another key keeps its native interpretation; only a standalone tap switches.
struct InputMethodGesture {
    enum Action: Equatable { case unhandled, consume, switchMethod, capsLock }
    private var fnDown = false
    private var fnUsed = false
    private var capsDown = false
    private var capsLocked = false
    private var lastFnSwitch: (code: UInt16, time: UInt64)?
    // Public SDK IOLLEvent.h: NX_ALPHASHIFT_STATELESS_MASK (physical press).
    static let capsPhysicalMask: UInt64 = 0x01000000
    mutating func reset(flags: CGEventFlags = []) {
        fnDown = false
        fnUsed = false
        capsDown = false
        capsLocked = flags.contains(.maskAlphaShift)
        lastFnSwitch = nil
    }
    private mutating func fnSwitch(code: UInt16, timestamp: UInt64) -> Action {
        // This hardware also emits key 179 for one Fn/Globe action. Coalesce
        // unlike representations of the same tap, while allowing repeated taps
        // of the same representation. No typed text or key log is retained.
        if let last = lastFnSwitch, last.code != code, timestamp >= last.time, timestamp - last.time < 150_000_000 {
            return .consume
        }
        lastFnSwitch = (code, timestamp)
        return .switchMethod
    }
    mutating func handle(
        type: CGEventType, code: UInt16, flags: CGEventFlags, repeated: Bool = false, otherKeysHeld: Bool = false,
        mode: InputMethodShortcut, timestamp: UInt64 = 0
    ) -> Action {
        guard [.keyDown, .keyUp, .flagsChanged].contains(type) else { return .unhandled }
        // Actual macOS 27 / M2 hardware test reports 179 for the input-source
        // action. It is not a Windows VK and must not enter the unknown-key stop.
        if code == 179 {
            guard type == .keyDown, !repeated, !otherKeysHeld, mode != .original else { return .consume }
            if fnDown && fnUsed { return .consume }
            if fnDown { fnUsed = true }
            return fnSwitch(code: code, timestamp: timestamp)
        }
        if code == 63 {
            let down = type == .keyDown || (type == .flagsChanged && flags.contains(.maskSecondaryFn))
            if down {
                if !fnDown {
                    fnDown = true
                    fnUsed = otherKeysHeld
                }
                return .consume
            }
            let toggle = fnDown && !fnUsed && !otherKeysHeld && mode != .original
            fnDown = false
            fnUsed = false
            return toggle ? fnSwitch(code: code, timestamp: timestamp) : .consume
        }
        if fnDown && type != .keyUp { fnUsed = true }
        if code == 57 {
            if repeated { return .consume }
            if type == .keyUp {
                capsDown = false
                return .consume
            }
            let locked = flags.contains(.maskAlphaShift)
            let physical = flags.rawValue & Self.capsPhysicalMask != 0
            let trigger: Bool
            if type == .keyDown || physical {
                trigger = !capsDown
                capsDown = true
            } else if capsDown {
                // Physical release: do not turn one press into two toggles.
                trigger = false
                capsDown = false
            } else {
                // Legacy keyboards report only the locking state change.
                trigger = locked != capsLocked
            }
            capsLocked = locked
            guard trigger else { return .consume }
            return mode == .original || otherKeysHeld ? .capsLock : .switchMethod
        }
        return .unhandled
    }
}
