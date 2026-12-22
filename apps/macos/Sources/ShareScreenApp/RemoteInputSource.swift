import Carbon

struct RemoteInputSource {
    static let abc = "com.apple.keylayout.ABC"
    static let zhuyin = "com.apple.inputmethod.TCIM.Zhuyin"
    private var candidate: UInt16?
    private var capsHeld = false
    mutating func cancelTap() { candidate = nil }
    mutating func handle(_ code: UInt16, down: Bool, held: Set<UInt16>, toggle: () -> Bool) -> Bool {
        if code == 57 {
            cancelTap()
            if capsHeld {
                capsHeld = down
                return true
            }
            if down && held.isEmpty && toggle() {
                capsHeld = true
                return true
            }
            return false
        }
        if code == 56 || code == 60 {
            if down {
                if !held.contains(code) { candidate = held.isEmpty ? code : nil }
            } else {
                if candidate == code && held == [code] { _ = toggle() }
                cancelTap()
            }
        } else {
            cancelTap()
        }
        return false
    }

    static func toggle() -> Bool {
        guard Thread.isMainThread, let source = TISCopyCurrentKeyboardInputSource()?.takeRetainedValue(),
            let id = TISGetInputSourceProperty(source, kTISPropertyInputSourceID)
        else { return false }
        let current = Unmanaged<CFString>.fromOpaque(id).takeUnretainedValue() as String
        guard current == abc || current == zhuyin else { return false }
        let filter = [kTISPropertyInputSourceID as String: current == abc ? zhuyin : abc]
        guard
            let items = TISCreateInputSourceList(filter as CFDictionary, false)?.takeRetainedValue()
                as? [TISInputSource],
            let next = items.first
        else { return false }
        return TISSelectInputSource(next) == noErr
    }
}
