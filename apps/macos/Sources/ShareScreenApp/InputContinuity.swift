import Foundation

/// A small, bounded delivery window for continuous trackpad deltas. Discrete
/// wheel notches bypass this buffer. Ownership changes discard all pending work.
struct ContinuousScrollDelivery {
    private struct Slice {
        let start: Double
        let x: Double, y: Double
        var delivered = 0.0
    }
    private var slices: [Slice] = []
    var pending: Bool { !slices.isEmpty || abs(remainderX) >= 1 || abs(remainderY) >= 1 }
    private var remainderX = 0.0, remainderY = 0.0
    static let duration = 0.016
    mutating func reset() { self = Self() }
    mutating func append(x: Int64, y: Int64, at now: Double) {
        guard now.isFinite, x != 0 || y != 0 else { return }
        if slices.count >= 64 {
            // Coalesce simultaneous bursts without extending their deadline.
            let last = slices.removeLast()
            slices.append(
                Slice(
                    start: last.start, x: last.x * (1 - last.delivered) + Double(x),
                    y: last.y * (1 - last.delivered) + Double(y)))
        } else {
            slices.append(Slice(start: now, x: Double(x), y: Double(y)))
        }
    }
    mutating func drain(at now: Double) -> (x: Int64, y: Int64) {
        guard now.isFinite else { return (0, 0) }
        var x = remainderX
        var y = remainderY
        for index in slices.indices {
            let fraction = min(1, max(slices[index].delivered, (now - slices[index].start) / Self.duration))
            let increment = fraction - slices[index].delivered
            x += slices[index].x * increment
            y += slices[index].y * increment
            slices[index].delivered = fraction
        }
        slices.removeAll { $0.delivered >= 1 }
        // Tiny floating point errors must not leave the last whole wheel unit
        // waiting forever after the final slice has completed.
        func whole(_ value: Double) -> Double {
            let nearest = value.rounded()
            return abs(value - nearest) < 0.000_001 ? nearest : value.rounded(.towardZero)
        }
        let outX = min(12_000, max(-12_000, whole(x)))
        let outY = min(12_000, max(-12_000, whole(y)))
        remainderX = x - outX
        remainderY = y - outY
        return (Int64(outX), Int64(outY))
    }
}

/// Only transient timeouts/Space transitions may re-arm an event tap. Security
/// input and revoked permissions always win; retries cannot loop indefinitely.
struct EventTapRecoveryBudget {
    private var attempts: [Double] = []
    mutating func allow(at now: Double, trusted: Bool, secure: Bool) -> Bool {
        guard now.isFinite, trusted, !secure else { return false }
        attempts.removeAll { now - $0 >= 10 || now < $0 }
        guard attempts.count < 3 else { return false }
        attempts.append(now)
        return true
    }
}

enum InputStopDisposition { case pause, disconnect }
