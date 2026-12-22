import CoreGraphics
import Foundation

/// Decides whether the pointer may leave the Mac for the other computer at an edge that leads
/// there. Pure: the controller supplies the time, the held modifier keys and the full-screen state.
///
/// Holding back keeps the pointer on the Mac. Pushing the edge twice within half a second
/// crosses anyway, so a held-back pointer never feels stuck.
struct EdgeCrossingGuard {
    enum Modifier: String, Codable, CaseIterable, Identifiable {
        case none, control, option, shift
        var id: String { rawValue }
        var title: String {
            switch self {
            case .none: return "不需要"
            case .control: return "Control"
            case .option: return "Option"
            case .shift: return "Shift"
            }
        }
        var flag: CGEventFlags? {
            switch self {
            case .none: return nil
            case .control: return .maskControl
            case .option: return .maskAlternate
            case .shift: return .maskShift
            }
        }
    }

    struct Settings: Codable, Equatable {
        /// Stay on the Mac near a corner of a Mac display.
        var corners = true
        /// Stay on the Mac while the front app fills the Mac display (games, video, slides).
        var fullScreen = true
        /// Cross only while this key is held.
        var modifier = Modifier.none
    }

    enum Hold: Equatable { case corner, fullScreen, modifier }

    /// Points from a corner of the Mac display where the pointer stays on the Mac.
    static let cornerSize: CGFloat = 12
    /// Two pushes against a held-back edge within this time cross anyway.
    static let doublePush: UInt64 = 500_000_000

    var settings = Settings()
    /// The pointer is pressed against an edge that leads to the other computer.
    private var pushing = false
    /// When the last held-back push began.
    private var heldPush: UInt64?
    /// Pushes kept on the Mac since control started (diagnostics).
    private(set) var heldPushes: UInt64 = 0

    /// What keeps the pointer on the Mac right now, if anything.
    static func hold(
        _ settings: Settings, location: CGPoint, display: CGRect, flags: CGEventFlags, fullScreen: () -> Bool
    ) -> Hold? {
        if let flag = settings.modifier.flag, !flags.contains(flag) { return .modifier }
        if settings.corners && inCorner(location, of: display) { return .corner }
        if settings.fullScreen && fullScreen() { return .fullScreen }
        return nil
    }

    static func inCorner(_ point: CGPoint, of display: CGRect) -> Bool {
        let size = cornerSize
        let nearX = point.x - display.minX < size || display.maxX - point.x <= size
        let nearY = point.y - display.minY < size || display.maxY - point.y <= size
        return nearX && nearY
    }

    /// True when one of `windows` covers the whole `display` (all in global top-left coordinates).
    static func fills(_ windows: [CGRect], display: CGRect) -> Bool {
        windows.contains { $0.insetBy(dx: -1, dy: -1).contains(display) }
    }

    /// The pointer moved away from every edge.
    mutating func leftEdge() { pushing = false }

    mutating func reset() {
        pushing = false
        heldPush = nil
        heldPushes = 0
    }

    /// Called for each sample that would cross. True lets it cross now.
    mutating func admit(_ hold: Hold?, at time: UInt64) -> Bool {
        let newPush = !pushing
        pushing = true
        guard hold != nil else {
            heldPush = nil
            return true
        }
        guard newPush else { return false }
        if let first = heldPush, time >= first, time - first <= Self.doublePush {
            heldPush = nil
            return true
        }
        heldPush = time
        heldPushes &+= 1
        return false
    }
}
