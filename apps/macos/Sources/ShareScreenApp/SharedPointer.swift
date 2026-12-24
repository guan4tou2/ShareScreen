import Foundation

/// One pointer for both computers: while this Mac controls a Windows that takes part, the
/// Windows computer's own mouse and keyboard drive the same pointer (shared.rs).
extension AppState {
    /// Starts or ends sharing as control starts and stops; called with every connection poll.
    func updateSharedPointer() {
        let wanted = sharedPeerInput && controlling && connectionState == "connected" && !reverseRequested
        if wanted, sharedTimer == nil {
            let onPeer = input.pointerOnPeer
            // Windows that does not take part says so here, and nothing starts.
            guard session.sharedPointer(active: true, onPeer: onPeer) else { return }
            sharedAnnounced = (onPeer, Date())
            let timer = Timer(timeInterval: 1.0 / 250, repeats: true) { [weak self] _ in self?.sharedTick() }
            RunLoop.main.add(timer, forMode: .common)
            sharedTimer = timer
        } else if !wanted, sharedTimer != nil {
            endSharedPointer()
        }
    }

    private func sharedTick() {
        guard controlling, connectionState == "connected" else {
            endSharedPointer()
            return
        }
        let events = session.sharedEvents()
        if !events.isEmpty { input.applyShared(events) }
        let onPeer = input.pointerOnPeer
        let due = sharedAnnounced.map { $0.onPeer != onPeer || Date().timeIntervalSince($0.at) >= 1 } ?? true
        if due, session.sharedPointer(active: true, onPeer: onPeer) { sharedAnnounced = (onPeer, Date()) }
    }

    func endSharedPointer() {
        sharedTimer?.invalidate()
        sharedTimer = nil
        sharedAnnounced = nil
        _ = session.sharedPointer(active: false, onPeer: false)
        input.endShared()
    }
}
