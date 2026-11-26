import Dispatch

/// Events queued before native screen positioning can carry the old location.
/// They must not overwrite the fresh Mac -> Mac or Windows -> Mac handoff.
/// This is a timestamp boundary, not a cooldown: newer motion passes immediately.
struct PointerHandoffBarrier {
    private var cutoff: UInt64 = 0
    mutating func reset() { cutoff = 0 }
    mutating func positioned(at timestamp: UInt64) { cutoff = max(cutoff, timestamp) }
    mutating func positionedNow() { positioned(at: DispatchTime.now().uptimeNanoseconds) }
    func discards(_ timestamp: UInt64) -> Bool { cutoff > 0 && timestamp > 0 && timestamp <= cutoff }
}
