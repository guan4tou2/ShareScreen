import AppKit

// Copy and paste of files (0.15): ⌘V on the Mac fetches files copied on Windows first, and
// Ctrl+V sent to Windows pushes files copied on the Mac first. Nothing else is intercepted:
// a paste on the same computer as the copy stays that computer's own paste.
extension AppState {
    /// With every status poll: announces files copied here and follows a paste in progress.
    func syncFilePaste() {
        guard let state = session.pasteState() else { return }
        if paste != state { paste = state }
        guard state.available else {
            if pendingPaste != nil { endPaste() }
            return
        }
        if let urls = clipboard.localFiles() {
            if let error = session.announcePaste(urls), !urls.isEmpty { connectionMessage = error }
        }
        if state.remote?.isEmpty == false, let transfer = state.remote_transfer {
            if pasteNoted?.transfer != transfer { pasteNoted = (transfer, clipboard.changeCount) }
        } else {
            pasteNoted = nil
        }
        followPaste(state)
    }
    /// The event tap saw a paste key. True when files move first; the key is then swallowed.
    func beginFilePaste(onWindows: Bool) -> Bool {
        guard pendingPaste == nil, let state = session.pasteState() else { return false }
        paste = state
        if onWindows {
            guard FilePasteGate.pushesToWindows(state, holdsFiles: clipboard.holdsFiles) else { return false }
        } else {
            guard
                FilePasteGate.fetchesFromWindows(
                    state, notedChange: pasteNoted?.change, changeCount: clipboard.changeCount)
            else { return false }
        }
        if let error = session.startPaste(fetch: !onWindows) {
            connectionMessage = error
            return false
        }
        let transfer = session.pasteState()?.status.transfer ?? 0
        pendingPaste = onWindows ? .onWindows(transfer) : .onMac(transfer)
        pastePanel.show(self)
        return true
    }
    private func followPaste(_ state: PasteState) {
        guard let pending = pendingPaste else { return }
        switch (pending, state.status.phase) {
        case (.onMac, "ready"):
            clipboard.applyFiles(state.status.paths.map { URL(fileURLWithPath: $0) })
            // These files are on this Mac's clipboard now: later pastes are the Mac's own,
            // until Windows copies again.
            pasteNoted = state.remote_transfer.map { ($0, Int.min) }
            pendingPaste = nil
            pastePanel.close()
            if !input.pasteOnMac() { connectionMessage = "檔案已放上 Mac 剪貼簿，按 ⌘V 貼上" }
        case (.onWindows, "delivered"):
            pendingPaste = nil
            pastePanel.close()
            if !input.pasteOnWindows() { connectionMessage = "檔案已放上 Windows 剪貼簿，在 Windows 貼上即可" }
        case (_, "failed"):
            // The panel stays with the reason until it is closed.
            pendingPaste = nil
        case (_, "cancelled"):
            // Cancelled here or on Windows: nothing to explain.
            pendingPaste = nil
            pastePanel.close()
        default:
            break
        }
    }
    /// Cancel button, stop of control: nothing is pasted.
    func cancelPaste() {
        session.cancelPaste()
        pendingPaste = nil
        pastePanel.close()
    }
    func dismissPaste() { pastePanel.close() }
    /// The session ended or sharing stopped.
    func endPaste() {
        pendingPaste = nil
        pasteNoted = nil
        paste = PasteState()
        pastePanel.close()
    }
}
