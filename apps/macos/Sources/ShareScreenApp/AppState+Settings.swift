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
        config.displayBindings = displayBindings
        config.receiverStableID = receiverStableID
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
