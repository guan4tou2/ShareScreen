import CoreGraphics
import Foundation

/// One pointer motion event, free of CGEvent so it can be recorded and replayed.
struct PointerSample: Codable, Equatable {
    enum Kind: String, Codable { case move, leftDrag, rightDrag }
    let kind: Kind
    /// CGEvent timestamp (monotonic nanoseconds); zero when unknown.
    let timestamp: UInt64
    let x: Double
    let y: Double
    let dx: Int64
    let dy: Int64
    let leftHeld: Bool
}

/// What the controller must do with one motion sample.
enum PointerDecision: Codable, Equatable {
    /// Leave the event to macOS unchanged.
    case pass
    /// The primary Mac surface is no longer known; control must stop.
    case sourceLost
    /// The native location belongs to no known Mac surface; pass the event.
    case missingSource
    /// The arrangement router rejected the step; control must stop.
    case routeFailed
    /// Send an absolute move to a Windows monitor. `entering` is the Mac -> Windows handoff.
    case windows(monitor: String, x: Int64, y: Int64, entering: Bool)
    /// The pointer is on a Mac surface. `warp` is the native position to set, if any.
    /// `returning` is the Windows -> Mac handoff. `consume` swallows the event after the warp.
    case mac(surface: String, warp: CGPoint?, returning: Bool, consume: Bool)
}

/// Pure pointer routing: sample + state in, decision out. No CGEvent, no system
/// calls, no clock. The controller performs the effects and owns failure handling.
enum PointerRouter {
    struct Geometry {
        let local: AppState.Block
        let blocks: [AppState.Block]
        var surfaces: [String: CGRect]
        let monitors: [String: RemoteMonitor]
    }

    struct State: Codable, Equatable {
        /// Logical arrangement point.
        var point: CGPoint
        /// Windows owns the pointer.
        var remote: Bool
        /// Last Mac surface that owned the pointer.
        var surfaceID: String?
    }

    struct Outcome: Equatable {
        var decision: PointerDecision = .pass
        /// A local move reached a clamped native edge (statistics only).
        var edge = false
        /// A Mac window drag skipped over a Windows surface (statistics only).
        var macDrag = false
        /// The pointer reached the other computer but the crossing guard kept it on the Mac.
        var held = false
    }

    typealias Route = (_ x: Int64, _ y: Int64, _ dx: Int64, _ dy: Int64) -> NativeInputRouter.Step?
    /// A sample that would move the pointer to the other computer.
    enum Crossing: Equatable {
        /// Leaving the Mac at `location` on the Mac display `display` (native coordinates).
        case toPeer(location: CGPoint, display: CGRect)
        /// Returning from the other computer to the Mac.
        case toMac
    }
    /// Asked once per sample that would cross; false keeps the pointer where it is.
    typealias Admit = (Crossing) -> Bool

    private static func pixel(_ step: NativeInputRouter.Step, block: AppState.Block, monitor: RemoteMonitor) -> (
        x: Int64, y: Int64
    ) {
        (
            Int64(Double(step.localX) / Double(max(1, block.width - 1)) * Double(max(0, monitor.width - 1))),
            Int64(Double(step.localY) / Double(max(1, block.height - 1)) * Double(max(0, monitor.height - 1)))
        )
    }

    static func step(
        _ sample: PointerSample, state: inout State, geometry: Geometry,
        scale: inout InputMotionScale, gain: Double, admit: Admit = { _ in true }, route: Route
    ) -> Outcome {
        var outcome = Outcome()
        guard var native = geometry.surfaces[geometry.local.id] else {
            outcome.decision = .sourceLost
            return outcome
        }
        let wasRemote = state.remote
        let dx = sample.dx
        let dy = sample.dy
        var activeBlock = geometry.local
        var nativeCrossing = false
        var observedID: String?
        var edgeX = wasRemote
        var edgeY = wasRemote
        if !wasRemote {
            guard
                let motion = NativeSurfaceMapping.motion(
                    at: CGPoint(x: sample.x, y: sample.y), dx: dx, dy: dy,
                    surfaces: geometry.surfaces, blocks: geometry.blocks, preferred: state.surfaceID)
            else {
                outcome.decision = .missingSource
                return outcome
            }
            native = motion.bounds
            activeBlock = motion.block
            state.point = motion.point
            edgeX = motion.edgeX
            edgeY = motion.edgeY
            nativeCrossing = motion.nativeCrossing
            observedID = motion.observedID
            outcome.edge = edgeX || edgeY
        }
        // Native locations already include macOS tracking/acceleration.
        // Route relative deltas only at a clamped edge, never in the interior.
        let remoteMotion = wasRemote ? scale.movement(dx: dx, dy: dy, gain: gain) : (x: dx, y: dy)
        let routedX =
            wasRemote
            ? remoteMotion.x
            : NativeSurfaceMapping.logicalDelta(dx, logical: activeBlock.width, native: native.width)
        let routedY =
            wasRemote
            ? remoteMotion.y
            : NativeSurfaceMapping.logicalDelta(dy, logical: activeBlock.height, native: native.height)
        let previousPoint = state.point
        guard
            let step = route(
                Int64(state.point.x), Int64(state.point.y),
                edgeX ? routedX : 0, edgeY ? routedY : 0)
        else {
            outcome.decision = .routeFailed
            return outcome
        }
        var id = step.id
        state.point = CGPoint(x: Double(step.x), y: Double(step.y))
        let dragging = sample.kind == .leftDrag && sample.leftHeld
        if !wasRemote && dragging
            && (geometry.monitors[id] != nil || (id == activeBlock.id && (edgeX || edgeY)))
        {
            guard
                let jump = NativeSurfaceMapping.dragDestination(
                    source: activeBlock, point: state.point, dx: dx, dy: dy,
                    blocks: geometry.blocks, nativeIDs: Set(geometry.surfaces.keys))
            else {
                return outcome
            }
            id = jump.id
            state.point = jump.point
            outcome.macDrag = true
        }
        // macOS has already moved the cursor across a native edge, and the
        // arrangement leads to the same surface: the native and the logical edge
        // agree. Accept where the cursor is. Warping here would put it at a point
        // computed from this one sample, which jumps ahead and, when events are
        // queued, pulls the cursor back (measured: 215-383 points on 2026-11-26).
        let location = CGPoint(x: sample.x, y: sample.y)
        if !wasRemote, id != activeBlock.id, geometry.monitors[id] == nil,
            let bounds = geometry.surfaces[id], let block = geometry.blocks.first(where: { $0.id == id })
        {
            if (nativeCrossing && id == observedID) || bounds.contains(location) {
                state.surfaceID = id
                state.point = NativeSurfaceMapping.logicalPoint(location, block: block, bounds: bounds)
                outcome.decision = .mac(surface: id, warp: nil, returning: false, consume: false)
                return outcome
            }
            // The cursor is on the last row or column and the destination lies
            // natively just beyond it: macOS carries it across with this very
            // event. Stay on the current surface and let it.
            let beyond = CGPoint(
                x: location.x + (edgeX ? (dx > 0 ? 2 : -2) : 0), y: location.y + (edgeY ? (dy > 0 ? 2 : -2) : 0))
            if bounds.contains(beyond) {
                state.point = previousPoint
                outcome.decision = .mac(surface: activeBlock.id, warp: nil, returning: false, consume: false)
                return outcome
            }
        }
        if let monitor = geometry.monitors[id], let block = geometry.blocks.first(where: { $0.id == id }) {
            // macOS keeps the cursor at the clamped native edge; passing the event leaves it there.
            if !wasRemote && !admit(.toPeer(location: location, display: native)) {
                state.point = previousPoint
                outcome.held = true
                outcome.decision = .mac(surface: activeBlock.id, warp: nil, returning: false, consume: false)
                return outcome
            }
            let (px, py) = pixel(step, block: block, monitor: monitor)
            state.remote = true
            outcome.decision = .windows(monitor: id, x: px, y: py, entering: !wasRemote)
            return outcome
        }
        if let destination = geometry.surfaces[id], let block = geometry.blocks.first(where: { $0.id == id }) {
            // Held on the other computer: stay at the last point there and keep the event from the Mac.
            if wasRemote && !admit(.toMac), let here = route(Int64(previousPoint.x), Int64(previousPoint.y), 0, 0),
                let monitor = geometry.monitors[here.id],
                let remoteBlock = geometry.blocks.first(where: { $0.id == here.id })
            {
                state.point = CGPoint(x: Double(here.x), y: Double(here.y))
                outcome.held = true
                let (px, py) = pixel(here, block: remoteBlock, monitor: monitor)
                outcome.decision = .windows(monitor: here.id, x: px, y: py, entering: false)
                return outcome
            }
            state.surfaceID = id
            if wasRemote {
                state.point = NativeSurfaceMapping.arrivalPoint(from: previousPoint, to: state.point, block: block)
                state.remote = false
            }
            if wasRemote || nativeCrossing || id != activeBlock.id {
                let location = NativeSurfaceMapping.nativePoint(state.point, block: block, bounds: destination)
                // The warp completes ordinary motion. Native window drags must
                // still receive the event with its corrected location.
                outcome.decision = .mac(
                    surface: id, warp: location, returning: wasRemote,
                    consume: wasRemote || sample.kind == .move)
            } else {
                outcome.decision = .mac(surface: id, warp: nil, returning: false, consume: false)
            }
        }
        return outcome
    }
}
