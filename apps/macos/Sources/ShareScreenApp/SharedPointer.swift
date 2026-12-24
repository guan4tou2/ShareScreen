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
            if let write = sharedWakePipe() { session.sharedNotify(fd: write) }
            // Input arrives through the pipe; this only repeats the announcement Windows needs
            // at least every three seconds, and drains anything a missed wake-up left.
            let timer = Timer(timeInterval: 0.25, repeats: true) { [weak self] _ in self?.sharedTick() }
            RunLoop.main.add(timer, forMode: .common)
            sharedTimer = timer
        } else if !wanted, sharedTimer != nil {
            endSharedPointer()
        }
    }

    /// Tells Windows at once when the pointer changes computers.
    func announceSharedPointer() {
        guard sharedTimer != nil else { return }
        let onPeer = input.pointerOnPeer
        if session.sharedPointer(active: true, onPeer: onPeer) { sharedAnnounced = (onPeer, Date()) }
    }

    private func sharedWakePipe() -> Int32? {
        if let sharedWake { return sharedWake.write }
        var fds: [Int32] = [0, 0]
        guard pipe(&fds) == 0 else { return nil }
        for fd in fds { _ = fcntl(fd, F_SETFL, fcntl(fd, F_GETFL) | O_NONBLOCK) }
        let read = fds[0]
        let source = DispatchSource.makeReadSource(fileDescriptor: read, queue: .main)
        source.setEventHandler { [weak self] in
            var buffer = [UInt8](repeating: 0, count: 64)
            while Darwin.read(read, &buffer, buffer.count) > 0 {}
            self?.drainShared()
        }
        source.resume()
        sharedWake = (fds[1], source)
        return fds[1]
    }

    private func drainShared() {
        guard sharedTimer != nil else { return }
        let events = session.sharedEvents()
        if !events.isEmpty { input.applyShared(events) }
    }

    private func sharedTick() {
        guard controlling, connectionState == "connected" else {
            endSharedPointer()
            return
        }
        drainShared()
        let onPeer = input.pointerOnPeer
        let due = sharedAnnounced.map { $0.onPeer != onPeer || Date().timeIntervalSince($0.at) >= 1 } ?? true
        if due, session.sharedPointer(active: true, onPeer: onPeer) { sharedAnnounced = (onPeer, Date()) }
    }

    func endSharedPointer() {
        sharedTimer?.invalidate()
        sharedTimer = nil
        sharedAnnounced = nil
        session.sharedNotify(fd: -1)
        _ = session.sharedPointer(active: false, onPeer: false)
        input.endShared()
    }
}
