import Foundation

/// Registration may lag creation. Never treat an existing or main display as a receiver.
enum VirtualDisplayRegistration {
    struct Status {
        let present: Bool
        let active: Bool
        let builtIn: Bool
        let main: UInt32
        func ready(for id: UInt32) -> Bool { present && active && !builtIn && main != id }
    }
    static func isNew(_ id: UInt32, original: Set<UInt32>) -> Bool {
        id != 0 && !original.isEmpty && !original.contains(id)
    }
    static func lookup<T>(
        current: () -> Bool, read: () async throws -> T?, delay: () async throws -> Void
    ) async throws -> T? {
        for attempt in 0..<6 {
            try Task.checkCancellation()
            guard current() else { throw CancellationError() }
            let result = try await read()
            try Task.checkCancellation()
            guard current() else { throw CancellationError() }
            if let result { return result }
            if attempt < 5 { try await delay() }
        }
        return nil
    }
    static func wait(
        for id: UInt32, original: Set<UInt32>, current: () -> Bool,
        observe: () -> Status, delay: () async throws -> Void
    ) async throws -> Bool {
        guard isNew(id, original: original) else { return false }
        for attempt in 0..<40 {
            try Task.checkCancellation()
            guard current() else { throw CancellationError() }
            if observe().ready(for: id) { return true }
            if attempt < 39 { try await delay() }
        }
        return false
    }
}
