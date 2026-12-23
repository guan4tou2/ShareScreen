import os

/// Connection transitions for `log show --predicate 'subsystem == "dev.sharescreen.app"'`.
/// States and counts only: no addresses, names or fingerprints.
enum ConnectionLog {
    static let logger = Logger(subsystem: "dev.sharescreen.app", category: "connection")
}
