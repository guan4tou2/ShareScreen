@testable import ShareScreenApp

extension SessionSnapshot {
    /// A connected peer must run this build's release; simulated peers report it.
    var fromSameRelease: SessionSnapshot {
        var snapshot = self
        snapshot.peer_app_version = StreamProfile.release
        return snapshot
    }
}
