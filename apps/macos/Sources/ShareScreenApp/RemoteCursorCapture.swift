import AppKit
import CoreGraphics

/// A balanced cursor lease. Each successful hide has exactly one successful show;
/// failed restoration remains pending so stop/availability checks can retry it.
final class RemoteCursorCapture {
    struct Operations {
        var takeForeground: () -> Bool
        var restoreForeground: () -> Void
        var associate: (Bool) -> CGError
        var hide: () -> CGError
        var show: () -> CGError

        static func native() -> Operations {
            let foreground = ForegroundLease()
            return Operations(
                takeForeground: foreground.take, restoreForeground: foreground.restore,
                associate: { CGAssociateMouseAndMouseCursorPosition($0 ? 1 : 0) },
                hide: { CGDisplayHideCursor(CGMainDisplayID()) },
                show: { CGDisplayShowCursor(CGMainDisplayID()) })
        }
    }
    private let operations: Operations
    private var foregroundTaken = false
    private var detached = false
    private var hidden = false
    private(set) var isEngaged = false
    var needsRestore: Bool { foregroundTaken || detached || hidden }

    init(operations: Operations = .native()) { self.operations = operations }

    func enter() -> String? {
        if isEngaged { return nil }
        if needsRestore, let error = restore() { return error }
        guard operations.takeForeground() else { return "無法接管 Mac 游標的前景狀態" }
        foregroundTaken = true
        let association = operations.associate(false)
        guard association == .success else {
            _ = restore()
            return "無法停止 Mac 游標移動（\(association.rawValue)）"
        }
        detached = true
        let visibility = operations.hide()
        guard visibility == .success else {
            let recovery = restore()
            return "無法隱藏 Mac 游標（\(visibility.rawValue)）" + (recovery.map { "；" + $0 } ?? "")
        }
        hidden = true
        isEngaged = true
        return nil
    }

    func restore() -> String? {
        isEngaged = false
        var errors: [String] = []
        if detached {
            let result = operations.associate(true)
            if result == .success { detached = false } else { errors.append("Mac 游標移動復原失敗（\(result.rawValue)）") }
        }
        // Attempt both operations even if one fails, so the local cursor can be seen.
        if hidden {
            let result = operations.show()
            if result == .success { hidden = false } else { errors.append("Mac 游標顯示復原失敗（\(result.rawValue)）") }
        }
        if !detached && !hidden && foregroundTaken {
            operations.restoreForeground()
            foregroundTaken = false
        }
        return errors.isEmpty ? nil : errors.joined(separator: "；")
    }
    deinit { _ = restore() }
}

/// CoreGraphics cursor hiding/association belongs to the foreground application.
/// Restore the prior Mac application only if our app still owns the foreground.
final class ForegroundLease {
    struct Operations {
        var rememberPrevious: () -> (() -> Void)?
        var hideWindows: () -> (() -> Void)
        var activate: () -> Bool
        var isActive: () -> Bool

        static func native() -> Operations {
            Operations(
                rememberPrevious: {
                    guard let front = NSWorkspace.shared.frontmostApplication,
                        front.processIdentifier != NSRunningApplication.current.processIdentifier
                    else { return nil }
                    return { if !front.isTerminated { _ = front.activate(options: [.activateIgnoringOtherApps]) } }
                },
                hideWindows: {
                    // Activation is required for the cursor lease, but must not raise
                    // our workspace, diagnostics or arrangement over the user's work.
                    let windows = NSApp.windows.filter {
                        $0.isVisible && !$0.isMiniaturized && $0.styleMask.contains(.titled) && $0.level == .normal
                    }
                    var closed = Set<ObjectIdentifier>()
                    let observers = windows.map { window in
                        NotificationCenter.default.addObserver(
                            forName: NSWindow.willCloseNotification, object: window, queue: nil
                        ) { _ in
                            closed.insert(ObjectIdentifier(window))
                        }
                    }
                    windows.forEach { $0.orderOut(nil) }
                    return {
                        observers.forEach { NotificationCenter.default.removeObserver($0) }
                        for window in windows
                        where !closed.contains(ObjectIdentifier(window))
                            && NSApp.windows.contains(where: { $0 === window }) && !window.isVisible
                            && !window.isMiniaturized
                        {
                            window.orderBack(nil)
                        }
                    }
                },
                activate: {
                    let current = NSRunningApplication.current
                    return current.isActive || current.activate(options: [.activateIgnoringOtherApps])
                }, isActive: { NSRunningApplication.current.isActive })
        }
    }
    private let operations: Operations
    private var previous: (() -> Void)?
    private var restoreWindows: (() -> Void)?
    init(operations: Operations = .native()) { self.operations = operations }
    func take() -> Bool {
        if restoreWindows != nil { return true }
        previous = operations.rememberPrevious()
        restoreWindows = operations.hideWindows()
        guard operations.activate() else {
            restoreWindows?()
            restoreWindows = nil
            previous = nil
            return false
        }
        return true
    }
    func restore() {
        guard let windows = restoreWindows else { return }
        restoreWindows = nil
        let prior = previous
        previous = nil
        let ownsForeground = operations.isActive()
        windows()
        if ownsForeground { prior?() }
    }
}
