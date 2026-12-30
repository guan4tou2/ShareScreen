import Foundation

struct InputTuning: Equatable {
    static let recommended = InputTuning(pointer: 1.5, scroll: 0.5)
    let pointer: Double, scroll: Double
    init(pointer: Double?, scroll: Double?) {
        self.pointer = Self.valid(pointer, range: 0.5...3, fallback: 1.5)
        self.scroll = Self.valid(scroll, range: 0.1...1.5, fallback: 0.5)
    }
    /// Windows's raw mouse counts grow with the mouse's DPI, so they get their own speed.
    static let sharedRecommended = 0.5
    static let sharedRange = 0.1...2.0
    static func sharedGain(_ value: Double?) -> Double {
        valid(value, range: sharedRange, fallback: sharedRecommended)
    }
    private static func valid(_ value: Double?, range: ClosedRange<Double>, fallback: Double) -> Double {
        guard let value, value.isFinite else { return fallback }
        return min(range.upperBound, max(range.lowerBound, value))
    }
}

/// Fractional wheel units and subpixel movement survive across device events.
/// Continuous trackpads report points; discrete wheels report notches/lines.
struct InputMotionScale {
    private var moveX = 0.0, moveY = 0.0, wheelX = 0.0, wheelY = 0.0
    mutating func reset() { self = Self() }
    private static func scaled(_ raw: Double, gain: Double, remainder: inout Double, limit: Double) -> Int64 {
        guard raw.isFinite, gain.isFinite else {
            remainder = 0
            return 0
        }
        let value = raw * gain + remainder
        if abs(value) >= limit {
            remainder = 0
            return value > 0 ? Int64(limit) : -Int64(limit)
        }
        let whole = value.rounded(.towardZero)
        remainder = value - whole
        return Int64(whole)
    }
    mutating func movement(dx: Int64, dy: Int64, gain: Double) -> (x: Int64, y: Int64) {
        (
            Self.scaled(Double(dx), gain: gain, remainder: &moveX, limit: 100_000),
            Self.scaled(Double(dy), gain: gain, remainder: &moveY, limit: 100_000)
        )
    }
    mutating func scroll(horizontal: Bool, continuous: Bool, points: Double, lines: Int64, gain: Double) -> Int64 {
        // 40 trackpad points per 120-unit Windows wheel notch. Preserve small
        // increments instead of multiplying each high-frequency trackpad event by 120.
        // A continuous event may have zero points on one axis (including phase
        // and momentum boundaries) while its coarse line field is nonzero.
        // Switching units there creates a sudden 40-unit burst. Zero is valid.
        let units = continuous ? points * 3 : Double(lines) * 120
        if horizontal { return Self.scaled(units, gain: gain, remainder: &wheelX, limit: 12_000) }
        return Self.scaled(units, gain: gain, remainder: &wheelY, limit: 12_000)
    }
}
