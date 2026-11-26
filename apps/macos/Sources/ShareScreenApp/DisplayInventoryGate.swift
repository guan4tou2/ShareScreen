import Foundation

/// Display configuration is stable between system notifications. A callback only
/// invalidates the revision; expensive reads stay on the controller's run loop.
final class DisplayInventoryGate {
    private let lock = NSLock()
    private var revision: UInt64 = 0
    private var validated: UInt64?
    func invalidate() {
        lock.lock()
        revision &+= 1
        lock.unlock()
    }
    func check(force: Bool = false, read: () -> Bool) -> Bool {
        lock.lock()
        let before = revision
        let cached = validated == revision
        lock.unlock()
        if cached && !force { return true }
        let valid = read()
        lock.lock()
        defer { lock.unlock() }
        guard valid, revision == before else {
            validated = nil
            return false
        }
        validated = before
        return true
    }
}
