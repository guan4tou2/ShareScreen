import CoreGraphics

/// When control may start again by itself after a reconnect.
enum ResumePolicy {
    static func resumes(
        chosen: Bool, wasActive: Bool, offered: Bool, arrangementReady: Bool, idle: Bool, locked: Bool
    ) -> Bool {
        chosen && wasActive && offered && arrangementReady && idle && !locked
    }
    /// The login window or the lock screen is in front.
    static func screenLocked() -> Bool {
        guard let session = CGSessionCopyCurrentDictionary() as? [String: Any] else { return true }
        return session["CGSSessionScreenIsLocked"] as? Bool == true
            || session[kCGSessionOnConsoleKey as String] as? Bool == false
    }
}
