import AppKit
import Carbon
import CoreGraphics

/// Native event tap on the main run loop; the transport callback must never block.
final class RemoteInputController {
    var tap: CFMachPort?
    var source: CFRunLoopSource?
    var router: NativeInputRouter?
    var local: AppState.Block?
    var blocks: [AppState.Block] = []
    var macSurfaces: [String: CGRect] = [:] {
        didSet {
            guard macSurfaces != oldValue else { return }
            geometry?.surfaces = macSurfaces
            if geometry != nil { trace?.append(PointerTraceEntry(event: .surfaces, surfaces: macSurfaces)) }
        }
    }
    var geometry: PointerRouter.Geometry?
    var layoutJSON = ""
    var trace: PointerTraceRecorder?
    var physicalDisplays: [String: CGDirectDisplayID] = [:]
    var virtualDisplayID: CGDirectDisplayID = 0
    let displayGate = DisplayInventoryGate()
    var displayObserverRegistered = false
    static let displayChanged: CGDisplayReconfigurationCallBack = { _, _, ref in
        guard let ref else { return }
        Unmanaged<DisplayInventoryGate>.fromOpaque(ref).takeUnretainedValue().invalidate()
    }
    var monitors: [String: RemoteMonitor] = [:]
    var point = CGPoint.zero
    var remote = false
    var foreground = ForegroundWatch()
    var nativeSurfaceID: String?
    var handoffBarrier = PointerHandoffBarrier()
    var routingStats = PointerRoutingStats()
    let cursorCapture = RemoteCursorCapture()
    var localKeys = Set<UInt16>()
    var remoteModifiers = Set<UInt16>()
    var remoteKeys = Set<UInt16>()
    var inputMethodGesture = InputMethodGesture()
    var inputMethodShortcut: InputMethodShortcut = .shift
    var options = InputOptions()
    /// Edge rules that keep the pointer on the Mac; settings survive restarts of control.
    var crossingSettings: EdgeCrossingGuard.Settings {
        get { crossing.settings }
        set { crossing.settings = newValue }
    }
    var crossing = EdgeCrossingGuard()
    /// Control＋Option＋L: the pointer stays on the computer it is on, in both directions.
    var pointerLocked = false
    /// The lock key went down; its key-up must not reach either computer.
    var lockKeyHeld = false
    /// Locked, and whether the pointer is on the other computer.
    var onPointerLock: ((Bool, Bool) -> Void)?
    /// The pointer came back from the other computer, at this global point.
    var onReturnToMac: ((CGPoint) -> Void)?
    static let emergencyReason = "已緊急停止遠端控制"
    /// The front app fills a Mac display; asked at most once a second per display.
    var fullScreenCache: (display: CGRect, time: UInt64, value: Bool)?
    var tuning = InputTuning.recommended
    /// Keys and buttons of Windows's own devices held down on this Mac (applyShared).
    var sharedKeys = Set<UInt16>()
    var sharedButtons = Set<Bool>()
    var sharedScroll = (horizontal: 0, vertical: 0)
    /// Fractions of a point the scaled mouse motion has not yet sent.
    var sharedCarry = (x: 0.0, y: 0.0)
    /// The pointer is on Windows now.
    var pointerOnPeer: Bool { remote }
    var motionScale = InputMotionScale()
    /// Speed of Windows's own mouse, set from the settings (InputTuning.sharedGain).
    var sharedGain = InputTuning.sharedRecommended
    func setTuning(_ tuning: InputTuning) {
        self.tuning = tuning
        motionScale.reset()
        scrollDelivery.reset()
        traceReset("tuning", scaleReset: true, gain: tuning.pointer)
    }
    /// Opt-in pointer trace. Records positions and routing decisions only.
    func beginTrace(_ recorder: PointerTraceRecorder) {
        trace = recorder
        if tap != nil { traceStart() }
    }
    func endTrace() -> PointerTraceRecorder? {
        defer { trace = nil }
        return trace
    }
    var routerState: PointerRouter.State {
        PointerRouter.State(point: point, remote: remote, surfaceID: nativeSurfaceID)
    }
    func traceStart() {
        guard let trace, let geometry else { return }
        trace.append(
            PointerTraceEntry(
                event: .start, state: routerState, layout: layoutJSON, localID: geometry.local.id,
                blocks: geometry.blocks, surfaces: geometry.surfaces, monitors: Array(geometry.monitors.values),
                gain: tuning.pointer))
    }
    func traceReset(_ note: String, scaleReset: Bool = false, positionedAt: UInt64? = nil, gain: Double? = nil) {
        guard let trace, geometry != nil else { return }
        trace.append(
            PointerTraceEntry(
                event: .reset, state: routerState, positionedAt: positionedAt, gain: gain,
                scaleReset: scaleReset ? true : nil, note: note))
    }
    var localButtons = Set<String>()
    let injectionTag: Int64 = 0x53534352
    var send: (([String: Any]) -> Bool)?
    var onStop: ((String, InputStopDisposition) -> Void)?
    var onRecovery: ((String) -> Void)?
    /// Nanoseconds the current motion event waited before this callback ran.
    var eventWait: UInt64 = 0
    var waitMicros: UInt32? { eventWait > 0 ? UInt32(clamping: eventWait / 1000) : nil }
    /// Native location of each motion event while the Mac owns the pointer.
    var onMacPointer: ((CGPoint) -> Void)?
    /// Informational only: control continues. Each distinct notice is reported once per start.
    var onNotice: ((String) -> Void)?
    /// A paste key: true when the application moves files first and pastes later itself.
    /// The argument is true for a paste on Windows. Main thread, called from the event tap.
    var onFilePaste: ((Bool) -> Bool)?
    /// The V of a paste the application took: its repeats and release are swallowed too.
    var swallowingPasteKey = false
    var reportedNotices = Set<String>()
    var recoveryBudget = EventTapRecoveryBudget()
    var spaceObserver: NSObjectProtocol?
    var scrollTimer: Timer?
    var scrollDelivery = ContinuousScrollDelivery()
    var onOwnership: ((Bool) -> Void)?
    var isRunning: Bool { tap != nil }
    deinit { stop() }

    func transmit(_ input: [String: Any]) -> Bool {
        if send?(input) == true { return true }
        stop(reason: "遠端傳送失敗，已恢復本機輸入")
        return false
    }
    func sample(_ type: CGEventType, _ event: CGEvent) -> PointerSample {
        PointerSample(
            kind: type == .leftMouseDragged ? .leftDrag : type == .rightMouseDragged ? .rightDrag : .move,
            timestamp: event.timestamp, x: event.location.x, y: event.location.y,
            dx: event.getIntegerValueField(.mouseEventDeltaX), dy: event.getIntegerValueField(.mouseEventDeltaY),
            leftHeld: localButtons.contains("left"))
    }
    func releaseLocalHeldInputs() {
        for code in localKeys {
            if let up = CGEvent(keyboardEventSource: nil, virtualKey: code, keyDown: false) {
                if KeyMapping.modifierFlag(code) != nil { up.type = .flagsChanged }
                up.flags = []
                up.setIntegerValueField(.eventSourceUserData, value: injectionTag)
                up.post(tap: .cghidEventTap)
            }
        }
        for button in localButtons {
            let type: CGEventType = button == "left" ? .leftMouseUp : .rightMouseUp
            if let up = CGEvent(
                mouseEventSource: nil, mouseType: type, mouseCursorPosition: CGEvent(source: nil)?.location ?? .zero,
                mouseButton: button == "left" ? .left : .right)
            {
                up.setIntegerValueField(.eventSourceUserData, value: injectionTag)
                up.post(tap: .cghidEventTap)
            }
        }
        localKeys.removeAll()
        localButtons.removeAll()
    }
}
