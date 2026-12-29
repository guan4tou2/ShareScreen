import Foundation

// The session library reports phases as strings. The app converts them once, where a snapshot
// is read, and keeps only these cases, so an impossible phase cannot be written. A value the
// app does not know maps to the safe resting case. Raw values are the session's names, for logs.

/// The connection to the paired computer.
enum ConnectionPhase: String {
    case disconnected, connecting, reconnecting, connected
    /// Connected only to update the peer's app; control, screens and the clipboard wait.
    case updating
    /// The last attempt failed; connectionMessage says why.
    case error

    init(session state: String) { self = Self(rawValue: state) ?? .disconnected }
    /// Nothing is connected or trying to connect.
    var isIdle: Bool { self == .disconnected || self == .error }
}

/// The extended desktop's video stream.
enum VideoPhase: String {
    case off, preparing, ready, active, presented, stopping
    /// The stream failed; videoMessage says why.
    case error

    init(session phase: String) { self = Self(rawValue: phase) ?? .off }
    /// Nothing runs: a new stream can start and settings can change.
    var isIdle: Bool { self == .off || self == .error }
    /// Not in the middle of starting or stopping.
    var isSettled: Bool { isIdle || self == .active }
    /// Asked for and not yet showing.
    var isStarting: Bool { self == .preparing || self == .ready }
}

/// Pairing with a new computer by one-time code.
enum PairingPhase: String {
    case idle, connecting, complete
    case waitingApproval = "waiting_approval"
    /// The attempt failed; pairingMessage says why. Also any phase this app does not know.
    case failed = "error"

    init(session phase: String) { self = Self(rawValue: phase) ?? .failed }
    /// A pairing attempt is running; another must not start.
    var isBusy: Bool { self == .connecting || self == .waitingApproval }
}

extension VideoSnapshot {
    var videoPhase: VideoPhase { VideoPhase(session: phase) }
}

extension SessionSnapshot {
    var connectionPhase: ConnectionPhase { ConnectionPhase(session: state) }
}

extension PairingSnapshot {
    var pairingPhase: PairingPhase { PairingPhase(session: phase) }
}
