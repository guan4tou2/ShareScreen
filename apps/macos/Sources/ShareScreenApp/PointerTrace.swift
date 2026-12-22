import CoreGraphics
import Foundation

/// One line of an opt-in pointer trace. It holds pointer positions and routing
/// decisions only: never key codes, text, window titles or screen content.
struct PointerTraceEntry: Codable, Equatable {
    enum Event: String, Codable {
        /// Control started (or recording began while running): carries the geometry.
        case start
        /// A routed motion sample with its decision.
        case motion
        /// A motion sample discarded by the handoff barrier as older than the last warp.
        case stale
        /// macOS moved a native surface (for example the virtual display origin).
        case surfaces
        /// The controller changed pointer state outside routing (stop, tap recovery, Space change, tuning).
        case reset
    }
    var event: Event
    var sample: PointerSample?
    /// Router state before a motion sample, or the new state for start/reset.
    var state: PointerRouter.State?
    var decision: PointerDecision?
    /// Monotonic nanoseconds when a warp completed and the handoff barrier moved.
    var positionedAt: UInt64?
    var layout: String?
    var localID: String?
    var blocks: [AppState.Block]?
    var surfaces: [String: CGRect]?
    var monitors: [RemoteMonitor]?
    var gain: Double?
    /// A reset that also cleared the fractional pointer-scale remainders.
    var scaleReset: Bool?
    /// Microseconds the event waited before the event tap callback ran.
    var waitMicros: UInt32?
    /// The crossing guard kept this sample on the Mac.
    var held: Bool?
    var note: String?
}

struct PointerTrace: Codable, Equatable {
    static let formatVersion = 1
    var format = PointerTrace.formatVersion
    var appVersion: String
    var entries: [PointerTraceEntry]
}

/// Bounded in-memory recorder. Appending never blocks or touches the disk, so it
/// is safe inside the event tap; the file is written once when recording ends.
final class PointerTraceRecorder {
    static let capacity = 10_000
    static let duration: TimeInterval = 60
    private(set) var entries: [PointerTraceEntry] = []
    let capacity: Int

    init(capacity: Int = PointerTraceRecorder.capacity) {
        self.capacity = max(0, capacity)
        entries.reserveCapacity(self.capacity)
    }

    var isFull: Bool { entries.count >= capacity }

    func append(_ entry: PointerTraceEntry) {
        guard !isFull else { return }
        entries.append(entry)
    }

    /// Marks when the warp requested by a recorded decision actually completed.
    func setPositioned(_ time: UInt64, at index: Int) {
        guard entries.indices.contains(index) else { return }
        entries[index].positionedAt = time
    }

    /// Writes the trace as a private local file and returns its location.
    func write(directory: String, appVersion: String, now: Date = Date()) throws -> URL {
        let folder = URL(fileURLWithPath: directory).appendingPathComponent("traces")
        try FileManager.default.createDirectory(
            at: folder, withIntermediateDirectories: true, attributes: [.posixPermissions: 0o700])
        let formatter = DateFormatter()
        formatter.locale = Locale(identifier: "en_US_POSIX")
        formatter.dateFormat = "yyyyMMdd-HHmmss"
        let file = folder.appendingPathComponent("pointer-trace-\(formatter.string(from: now)).json")
        let encoder = JSONEncoder()
        encoder.outputFormatting = [.sortedKeys]
        let data = try encoder.encode(PointerTrace(appVersion: appVersion, entries: entries))
        guard
            FileManager.default.createFile(
                atPath: file.path, contents: data, attributes: [.posixPermissions: 0o600])
        else {
            throw CocoaError(.fileWriteUnknown)
        }
        return file
    }
}

/// Offline analysis of a recorded trace. Used by tests and by defect triage.
enum PointerTraceAnalysis {
    struct Mismatch: Equatable {
        let index: Int
        let recorded: PointerDecision?
        let replayed: PointerDecision?
    }

    struct Bounce: Equatable {
        /// Entry index of the crossing that was undone.
        let index: Int
        let from: String
        let to: String
        let nanoseconds: UInt64
    }

    struct Freeze: Equatable {
        /// Entry index of the decision that warped the cursor.
        let index: Int
        /// Time from the completed warp until the native location moved again.
        let nanoseconds: UInt64
        /// Motion samples that reported movement while the location stayed put.
        let samples: Int
    }

    struct SnapBack: Equatable {
        /// Entry index of the Windows -> Mac decision that warped the cursor.
        let index: Int
        /// How far the native cursor travelled from its frozen position before the warp took effect.
        let points: Double
    }

    enum ReplayError: Error, Equatable {
        case unsupportedFormat(Int)
        case motionBeforeStart(Int)
        case incompleteStart(Int)
    }

    struct Replay: Equatable {
        /// Where today's router decides differently from the recording.
        /// Empty means the router still reproduces the recorded session exactly.
        let mismatches: [Mismatch]
        /// The same trace with every motion decision replaced by today's decision.
        let replayed: PointerTrace
    }

    /// Re-runs every recorded sample through the current router.
    static func replay(_ trace: PointerTrace) throws -> Replay {
        guard trace.format == PointerTrace.formatVersion else {
            throw ReplayError.unsupportedFormat(trace.format)
        }
        var mismatches: [Mismatch] = []
        var replayed = trace
        var router: NativeInputRouter?
        var geometry: PointerRouter.Geometry?
        var state = PointerRouter.State(point: .zero, remote: false, surfaceID: nil)
        var scale = InputMotionScale()
        var gain = InputTuning.recommended.pointer
        var barrier = PointerHandoffBarrier()
        for (index, entry) in trace.entries.enumerated() {
            switch entry.event {
            case .start:
                guard let layout = entry.layout, let blocks = entry.blocks, let surfaces = entry.surfaces,
                    let monitors = entry.monitors,
                    let local = blocks.first(where: { $0.id == entry.localID })
                else {
                    throw ReplayError.incompleteStart(index)
                }
                router = try NativeInputRouter(layout: layout, ids: blocks.map(\.id))
                geometry = PointerRouter.Geometry(
                    local: local, blocks: blocks, surfaces: surfaces,
                    monitors: Dictionary(monitors.map { ($0.id, $0) }, uniquingKeysWith: { first, _ in first }))
                state = entry.state ?? PointerRouter.State(point: .zero, remote: false, surfaceID: nil)
                gain = entry.gain ?? gain
                scale.reset()
                barrier.reset()
            case .surfaces:
                if let surfaces = entry.surfaces { geometry?.surfaces = surfaces }
            case .reset:
                if let next = entry.state { state = next }
                if let next = entry.gain { gain = next }
                if entry.scaleReset == true { scale.reset() }
                if let positioned = entry.positionedAt { barrier.positioned(at: positioned) }
            case .stale:
                guard let sample = entry.sample else { continue }
                if !barrier.discards(sample.timestamp) {
                    mismatches.append(Mismatch(index: index, recorded: nil, replayed: .pass))
                }
            case .motion:
                guard let sample = entry.sample else { continue }
                guard let router, let geometry else { throw ReplayError.motionBeforeStart(index) }
                let before = state
                let outcome = PointerRouter.step(
                    sample, state: &state, geometry: geometry,
                    scale: &scale, gain: gain, admit: { _ in entry.held != true }
                ) { x, y, dx, dy in
                    router.step(x: x, y: y, dx: dx, dy: dy)
                }
                if outcome.decision != entry.decision || before != entry.state {
                    mismatches.append(Mismatch(index: index, recorded: entry.decision, replayed: outcome.decision))
                }
                replayed.entries[index].state = before
                replayed.entries[index].decision = outcome.decision
                switch outcome.decision {
                case .windows(_, _, _, let entering):
                    if entering { scale.reset() }
                case .mac(_, _, let returning, _):
                    if returning { scale.reset() }
                default:
                    break
                }
                if let positioned = entry.positionedAt { barrier.positioned(at: positioned) }
            }
        }
        return Replay(mismatches: mismatches, replayed: replayed)
    }

    /// Finds warps after which the native cursor location stayed on the warp
    /// target for at least `minimum` although the mouse kept reporting movement.
    /// This is the recorded shape of "the cursor is stuck after crossing": macOS
    /// suppresses local mouse movement for a while after a warp.
    /// It reads recorded native locations, so it describes the recording itself;
    /// replaying through a newer router cannot change the result.
    static func freezes(_ trace: PointerTrace, minimum: UInt64 = 100_000_000) -> [Freeze] {
        var result: [Freeze] = []
        let entries = trace.entries
        for (index, entry) in entries.enumerated() {
            guard entry.event == .motion, case .mac(_, let warp?, _, _)? = entry.decision,
                let positioned = entry.positionedAt
            else { continue }
            var moving = 0
            var released: UInt64?
            for later in entries[(index + 1)...] {
                if later.event == .start || later.event == .reset { break }
                guard let sample = later.sample, later.event == .motion else { continue }
                if abs(sample.x - warp.x) > 0.5 || abs(sample.y - warp.y) > 0.5 {
                    released = sample.timestamp
                    break
                }
                if sample.dx != 0 || sample.dy != 0 { moving += 1 }
            }
            // The first sample after a warp repeats the warp displacement; it is not user motion.
            guard let released, released > positioned, moving > 1, released - positioned >= minimum else { continue }
            result.append(Freeze(index: index, nanoseconds: released - positioned, samples: moving - 1))
        }
        return result
    }

    /// Finds Windows -> Mac handoffs where the native cursor started moving before
    /// the warp, which then pulled it back to the landing point. The samples
    /// discarded as older than the warp show where the cursor had been. This is the recorded shape
    /// of "the cursor jumps back after returning to the Mac".
    /// Like `freezes`, it describes the recording itself.
    static func snapBacks(_ trace: PointerTrace, minimum: Double = 20) -> [SnapBack] {
        var result: [SnapBack] = []
        let entries = trace.entries
        for (index, entry) in entries.enumerated() {
            guard entry.event == .motion, case .mac(_, _?, true, _)? = entry.decision, let origin = entry.sample
            else { continue }
            // While Windows owns the pointer the native cursor is frozen at the
            // location of the triggering sample. Discarded samples that left it
            // show the cursor moving before it was positioned.
            var farthest = 0.0
            for later in entries[(index + 1)...] {
                guard later.event == .stale, let sample = later.sample else { break }
                farthest = max(farthest, hypot(sample.x - origin.x, sample.y - origin.y))
            }
            if farthest >= minimum { result.append(SnapBack(index: index, points: farthest)) }
        }
        return result
    }

    /// Finds changes from one Mac surface to another where macOS moved the
    /// cursor across a native edge that is not a passage in the arrangement.
    /// The router did not position the cursor, and the logical position jumps:
    /// the two surfaces touch natively at a place where they do not touch
    /// logically. A native crossing at an edge both arrangements share keeps
    /// the logical position continuous and is not reported.
    /// Returns the entry indices.
    static func nativeLeaks(_ trace: PointerTrace) -> [Int] {
        var result: [Int] = []
        var current: String?
        let motions = trace.entries.enumerated().filter { $0.element.event == .motion }
        for (position, item) in motions.enumerated() {
            let entry = item.element
            guard let decision = entry.decision else { continue }
            switch decision {
            case .windows:
                current = nil
            case .mac(let surface, let warp, _, _):
                defer { current = surface }
                guard let previous = current, previous != surface, warp == nil, let sample = entry.sample,
                    let before = entry.state?.point, position + 1 < motions.count,
                    let after = motions[position + 1].element.state?.point
                else { continue }
                let travelled = hypot(after.x - before.x, after.y - before.y)
                let moved = hypot(Double(sample.dx), Double(sample.dy))
                if travelled > 2 * moved + 100 { result.append(item.offset) }
            default:
                break
            }
        }
        return result
    }

    /// Finds crossings that are undone within `window`: the pointer moves from
    /// surface A to B and is back on A before the window ends. This is the
    /// recorded shape of "the cursor jumps back".
    static func bounces(_ trace: PointerTrace, window: UInt64 = 200_000_000) -> [Bounce] {
        var result: [Bounce] = []
        var current: String?
        var last: (index: Int, from: String, to: String, time: UInt64, dx: Int64, dy: Int64)?
        for (index, entry) in trace.entries.enumerated() {
            if entry.event == .start || entry.event == .reset {
                current = entry.state?.remote == true ? nil : entry.state?.surfaceID
                last = nil
                continue
            }
            guard entry.event == .motion, let sample = entry.sample, let decision = entry.decision else { continue }
            let surface: String?
            switch decision {
            case .windows(let monitor, _, _, _): surface = monitor
            case .mac(let id, _, _, _): surface = id
            default: surface = nil
            }
            guard let surface else { continue }
            defer { current = surface }
            guard let previous = current, previous != surface else { continue }
            // A hand that reverses direction crosses back on purpose. Only a return
            // while the mouse keeps its direction (or rests) is a defect.
            if let crossing = last, crossing.from == surface, crossing.to == previous,
                sample.timestamp >= crossing.time, sample.timestamp - crossing.time <= window,
                crossing.dx * sample.dx + crossing.dy * sample.dy >= 0
            {
                result.append(
                    Bounce(
                        index: crossing.index, from: crossing.from, to: crossing.to,
                        nanoseconds: sample.timestamp - crossing.time))
            }
            last = (index, previous, surface, sample.timestamp, sample.dx, sample.dy)
        }
        return result
    }
}
