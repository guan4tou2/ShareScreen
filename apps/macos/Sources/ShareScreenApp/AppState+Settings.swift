import AppKit
import SwiftUI

/// 保存的連線與輸入設定。
extension AppState {
    /// The settings every save writes, whether it comes from "apply" or a connection change.
    func fillConnectionSettings(_ config: inout StoredConfigV1) {
        config.pairedPeer = expectedFingerprint
        config.lastAddress = remoteAddress
        config.automaticConnection = automaticConnection
        config.inputMethodShortcut = inputMethodShortcut.rawValue
        config.pointerGain = pointerGain
        config.scrollGain = scrollGain
        config.preferredMode = preferredMode
        config.peerName = String(peerDisplayName.prefix(64))
        config.clipboardSync = clipboardSync
        config.displayBindings = displayBindings
        config.receiverStableID = receiverStableID
    }
    /// The user changed the clipboard setting: save it and tell the session at once.
    func updateClipboardSync() {
        saveConnectionSettings()
        guard connectionState == "connected", clipboardSupported else { return }
        _ = session.clipboardEnable(clipboardSync)
        clipboard.reset()
    }
    /// Runs with every status poll (five times a second while a session exists).
    func syncClipboard(_ snapshot: SessionSnapshot) {
        let supported = snapshot.state == "connected" && snapshot.clipboard_supported == true
        if clipboardSupported != supported { clipboardSupported = supported }
        guard supported else {
            clipboardAnnounced = false
            return
        }
        if !clipboardAnnounced {
            // Once per connection. Start from now: nothing copied earlier is shared.
            clipboardAnnounced = true
            _ = session.clipboardEnable(clipboardSync)
            clipboard.reset()
        }
        guard clipboardSync else { return }
        if let text = clipboard.localChange() { _ = session.clipboardOffer(text) }
        if let text = session.clipboardTake() { clipboard.apply(text) }
    }
    func saveConnectionSettings() {
        var config: StoredConfigV1
        switch store.load() {
        case .found(let found): config = found
        case .missing: config = StoredConfigV1()
        case .corrupt: return
        }
        fillConnectionSettings(&config)
        do { try store.save(config) } catch { alertMessage = "連線設定保存失敗：\(error)" }
    }
    func updateInputTuning() {
        let tuning = InputTuning(pointer: pointerGain, scroll: scrollGain)
        pointerGain = tuning.pointer
        scrollGain = tuning.scroll
        input.setTuning(tuning)
        saveConnectionSettings()
    }
}
