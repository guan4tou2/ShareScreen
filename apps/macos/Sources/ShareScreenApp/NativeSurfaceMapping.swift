import CoreGraphics
import Foundation

/// Keeps saved logical arrangement independent of native virtual-display placement.
enum NativeSurfaceMapping {
    struct Motion {
        let block: AppState.Block
        let bounds: CGRect
        let point: CGPoint
        let edgeX: Bool
        let edgeY: Bool
        let nativeCrossing: Bool
        /// The Mac surface that natively contains the location, before edge attribution.
        let observedID: String
    }
    /// A Quartz transition is only an observation, not a logical ownership change.
    /// Windows may sit between two adjacent native Mac displays in the saved layout.
    static func motion(
        at point: CGPoint, dx: Int64, dy: Int64, surfaces: [String: CGRect], blocks: [AppState.Block],
        preferred: String?
    ) -> Motion? {
        guard let observed = source(at: point, surfaces: surfaces, preferred: preferred) else { return nil }
        var id = observed.id
        var bounds = observed.bounds
        var crossing = false
        if let preferred, preferred != observed.id, let previous = surfaces[preferred],
            (dx < 0 && point.x <= previous.minX || dx > 0 && point.x >= previous.maxX - 1
                || dy < 0 && point.y <= previous.minY || dy > 0 && point.y >= previous.maxY - 1)
        {
            id = preferred
            bounds = previous
            crossing = true
        }
        guard let block = blocks.first(where: { $0.id == id }) else { return nil }
        return Motion(
            block: block, bounds: bounds, point: logicalPoint(point, block: block, bounds: bounds),
            edgeX: (dx < 0 && point.x <= bounds.minX) || (dx > 0 && point.x >= bounds.maxX - 1),
            edgeY: (dy < 0 && point.y <= bounds.minY) || (dy > 0 && point.y >= bounds.maxY - 1),
            nativeCrossing: crossing, observedID: observed.id)
    }
    /// Quartz can report the outer edge itself, outside CGRect's half-open interior.
    /// Accept only a one-point fringe; never bridge native gaps to a different screen.
    static func source(at point: CGPoint, surfaces: [String: CGRect], preferred: String?) -> (
        id: String, bounds: CGRect
    )? {
        guard point.x.isFinite, point.y.isFinite else { return nil }
        func touches(_ bounds: CGRect) -> Bool {
            bounds.width > 0 && bounds.height > 0 && point.x >= bounds.minX - 1 && point.x <= bounds.maxX + 1
                && point.y >= bounds.minY - 1 && point.y <= bounds.maxY + 1
        }
        if let preferred, let bounds = surfaces[preferred], touches(bounds) { return (preferred, bounds) }
        if let exact = surfaces.sorted(by: { $0.key < $1.key }).first(where: { $0.value.contains(point) }) {
            return (exact.key, exact.value)
        }
        guard let edge = surfaces.sorted(by: { $0.key < $1.key }).first(where: { touches($0.value) }) else {
            return nil
        }
        return (edge.key, edge.value)
    }
    static func logicalPoint(_ point: CGPoint, block: AppState.Block, bounds: CGRect) -> CGPoint {
        let x = min(max(0, point.x - bounds.minX), max(0, bounds.width - 1))
        let y = min(max(0, point.y - bounds.minY), max(0, bounds.height - 1))
        return CGPoint(
            x: Double(block.x) + x / max(1, bounds.width - 1) * Double(max(0, block.width - 1)),
            y: Double(block.y) + y / max(1, bounds.height - 1) * Double(max(0, block.height - 1)))
    }
    static func logicalDelta(_ delta: Int64, logical: Int64, native: Double) -> Int64 {
        guard delta != 0, native > 0 else { return 0 }
        let scaled = (Double(delta) * Double(max(1, logical)) / native).rounded()
        return delta > 0 ? max(1, Int64(min(100_000, max(0, scaled)))) : min(-1, Int64(max(-100_000, min(0, scaled))))
    }
    static func preservesMacDrag(type: CGEventType, leftHeld: Bool) -> Bool { type == .leftMouseDragged && leftHeld }
    /// Land just inside the edge crossed from Windows. Preserve a larger overshoot,
    /// the perpendicular coordinate and ordinary Mac drags; no timed input lockout.
    static func arrivalPoint(from: CGPoint, to: CGPoint, block: AppState.Block) -> CGPoint {
        let left = Double(block.x)
        let top = Double(block.y)
        let right = left + Double(block.width - 1)
        let bottom = top + Double(block.height - 1)
        let marginX = min(8, Double(max(0, block.width - 1)) / 2)
        let marginY = min(8, Double(max(0, block.height - 1)) / 2)
        var result = CGPoint(x: min(right, max(left, to.x)), y: min(bottom, max(top, to.y)))
        if from.x < left {
            result.x = max(result.x, left + marginX)
        } else if from.x > right {
            result.x = min(result.x, right - marginX)
        }
        if from.y < top {
            result.y = max(result.y, top + marginY)
        } else if from.y > bottom {
            result.y = min(result.y, bottom - marginY)
        }
        return result
    }
    static func nativePoint(_ point: CGPoint, block: AppState.Block, bounds: CGRect) -> CGPoint {
        CGPoint(
            x: bounds.minX
                + min(
                    bounds.width - 1,
                    max(0, (point.x - Double(block.x)) / Double(max(1, block.width - 1)) * max(0, bounds.width - 1))),
            y: bounds.minY
                + min(
                    bounds.height - 1,
                    max(0, (point.y - Double(block.y)) / Double(max(1, block.height - 1)) * max(0, bounds.height - 1))))
    }
    /// Mac window drags retain Mac ownership, skipping Windows surfaces along the drag direction.
    static func dragDestination(
        source: AppState.Block, point: CGPoint, dx: Int64, dy: Int64, blocks: [AppState.Block], nativeIDs: Set<String>
    ) -> (id: String, point: CGPoint)? {
        for block in blocks where block.id != source.id && nativeIDs.contains(block.id) {
            if dx > 0 && block.x >= source.x + source.width && point.y >= Double(block.y)
                && point.y < Double(block.y + block.height)
            {
                return (block.id, CGPoint(x: Double(block.x), y: point.y))
            }
            if dx < 0 && block.x + block.width <= source.x && point.y >= Double(block.y)
                && point.y < Double(block.y + block.height)
            {
                return (block.id, CGPoint(x: Double(block.x + block.width - 1), y: point.y))
            }
            if dy > 0 && block.y >= source.y + source.height && point.x >= Double(block.x)
                && point.x < Double(block.x + block.width)
            {
                return (block.id, CGPoint(x: point.x, y: Double(block.y)))
            }
            if dy < 0 && block.y + block.height <= source.y && point.x >= Double(block.x)
                && point.x < Double(block.x + block.width)
            {
                return (block.id, CGPoint(x: point.x, y: Double(block.y + block.height - 1)))
            }
        }
        return nil
    }
}

struct PointerRoutingStats: Equatable {
    var moves: UInt64 = 0
    var missingSource: UInt64 = 0
    var edges: UInt64 = 0
    var windowsEntries: UInt64 = 0
    var macReturns: UInt64 = 0
    var staleMoves: UInt64 = 0
    var macDrags: UInt64 = 0
    /// Pushes against an edge to the other computer that the crossing rules kept on the Mac.
    var heldCrossings: UInt64 = 0
    var tapRecoveries: UInt64 = 0
    var moveSamples: UInt64 = 0, moveTotalUS: UInt64 = 0, moveMaxUS: UInt64 = 0
    mutating func recordMove(nanoseconds: UInt64) {
        let us = nanoseconds / 1000
        moveSamples &+= 1
        moveTotalUS &+= us
        moveMaxUS = max(moveMaxUS, us)
    }
    var moveMeanMS: Double { moveSamples == 0 ? 0 : Double(moveTotalUS) / Double(moveSamples) / 1000 }
    var entrySamples: UInt64 = 0, entryTotalUS: UInt64 = 0, entryMaxUS: UInt64 = 0
    var entryWaitMaxUS: UInt64 = 0, entryCaptureMaxUS: UInt64 = 0, entrySendMaxUS: UInt64 = 0
    mutating func recordEntry(wait: UInt64, capture: UInt64, send: UInt64) {
        let elapsed = capture / 1000 + send / 1000
        entrySamples &+= 1
        entryTotalUS &+= elapsed
        entryMaxUS = max(entryMaxUS, elapsed)
        entryWaitMaxUS = max(entryWaitMaxUS, wait / 1000)
        entryCaptureMaxUS = max(entryCaptureMaxUS, capture / 1000)
        entrySendMaxUS = max(entrySendMaxUS, send / 1000)
    }
    var entryMeanMS: Double { entrySamples == 0 ? 0 : Double(entryTotalUS) / Double(entrySamples) / 1000 }
    var returnSamples: UInt64 = 0, returnTotalUS: UInt64 = 0, returnMaxUS: UInt64 = 0
    mutating func recordReturn(nanoseconds: UInt64) {
        let us = nanoseconds / 1000
        returnSamples &+= 1
        returnTotalUS &+= us
        returnMaxUS = max(returnMaxUS, us)
    }
    var returnMeanMS: Double { returnSamples == 0 ? 0 : Double(returnTotalUS) / Double(returnSamples) / 1000 }
    /// How long motion events waited before the event tap callback ran. The tap
    /// shares the main thread with the interface, so a long wait means something
    /// else was running there. Counts only; no positions.
    var waitMaxUS: UInt64 = 0, waitsOver20MS: UInt64 = 0, waitsOver50MS: UInt64 = 0
    var waitSamples: UInt64 = 0
    var waitSummary: String {
        let percent = waitSamples == 0 ? 0 : 100 * Double(waitsOver50MS) / Double(waitSamples)
        return String(
            format: "事件等待：%llu 筆，超過 50 ms 占 %.2f%%，最長 %.1f ms", waitSamples, percent, Double(waitMaxUS) / 1000)
    }
    mutating func recordWait(nanoseconds: UInt64) {
        waitSamples &+= 1
        let us = nanoseconds / 1000
        waitMaxUS = max(waitMaxUS, us)
        if us > 20_000 { waitsOver20MS &+= 1 }
        if us > 50_000 { waitsOver50MS &+= 1 }
    }
}
