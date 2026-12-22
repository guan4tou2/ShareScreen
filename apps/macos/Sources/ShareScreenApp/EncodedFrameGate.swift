import Foundation

/// Bounds encoder work and rejects late callbacks without retaining image buffers.
final class EncodedFrameGate {
    struct Ticket {
        let generation: UInt
        let started: UInt64
    }
    struct Snapshot: Equatable {
        let capturedFPS: Double
        let sentFPS: Double
        let droppedFPS: Double
        let averageEncodeMS: Double
        /// Time the session took to accept an encoded frame for the network.
        var averageSendMS: Double = 0
    }
    private struct Event {
        let time: UInt64
        let kind: Int
        let delay: Double
        var send: Double = 0
    }
    private let lock = NSLock()
    private let clock: () -> UInt64
    private var pending: [UInt: Ticket] = [:]
    private var sequence: UInt = 0
    private var events: [Event] = []
    init(clock: @escaping () -> UInt64 = { DispatchTime.now().uptimeNanoseconds }) { self.clock = clock }
    static func isFresh(_ ageMS: Double) -> Bool { ageMS.isFinite && ageMS >= 0 && ageMS <= 150 }
    // A static desktop may only yield one complete buffer. A cold encoder
    // may take longer than the steady-state latency budget on that one IDR.
    static func accepts(_ ageMS: Double, first: Bool) -> Bool {
        isFresh(ageMS) || (first && ageMS.isFinite && ageMS >= 0 && ageMS <= 2000)
    }
    private func record(_ kind: Int, delay: Double = 0, send: Double = 0) {
        let now = clock()
        events.removeAll { now >= $0.time && now - $0.time > 2_000_000_000 }
        if events.count >= 240 { events.removeFirst() }
        events.append(Event(time: now, kind: kind, delay: delay, send: send))
    }
    func acquire(generation: UInt) -> UInt? {
        lock.lock()
        defer { lock.unlock() }
        record(0)
        guard pending.count < 2, sequence < UInt(Int.max) else {
            record(2)
            return nil
        }
        sequence += 1
        pending[sequence] = Ticket(generation: generation, started: clock())
        return sequence
    }
    func complete(_ token: UInt) -> (ticket: Ticket, ageMS: Double)? {
        lock.lock()
        defer { lock.unlock() }
        guard let ticket = pending.removeValue(forKey: token) else { return nil }
        let now = clock()
        return (ticket, Double(now >= ticket.started ? now - ticket.started : 0) / 1_000_000)
    }
    func recordResult(sent: Bool, ageMS: Double, sendMS: Double = 0) {
        lock.lock()
        defer { lock.unlock() }
        record(sent ? 1 : 2, delay: ageMS, send: sendMS)
    }
    private var refreshes = 0
    /// Key frames the receiver asked for since this stream started.
    var refreshRequests: Int {
        lock.lock()
        defer { lock.unlock() }
        return refreshes
    }
    func recordRefreshRequest() {
        lock.lock()
        refreshes += 1
        lock.unlock()
    }
    func recordBackpressure() {
        lock.lock()
        defer { lock.unlock() }
        record(0)
        record(2)
    }
    func reset() {
        lock.lock()
        refreshes = 0
        pending.removeAll()
        events.removeAll()
        lock.unlock()
    }
    func snapshot() -> Snapshot {
        lock.lock()
        defer { lock.unlock() }
        let now = clock()
        events.removeAll { now >= $0.time && now - $0.time > 2_000_000_000 }
        let span = max(1, Double(now - (events.first?.time ?? now)) / 1_000_000_000)
        let sent = events.filter { $0.kind == 1 }
        return Snapshot(
            capturedFPS: Double(events.filter { $0.kind == 0 }.count) / span,
            sentFPS: Double(sent.count) / span, droppedFPS: Double(events.filter { $0.kind == 2 }.count) / span,
            averageEncodeMS: sent.isEmpty ? 0 : sent.map { $0.delay }.reduce(0, +) / Double(sent.count),
            averageSendMS: sent.isEmpty ? 0 : sent.map { $0.send }.reduce(0, +) / Double(sent.count))
    }
}
