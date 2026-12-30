import AppKit
import SwiftUI

/// 保存的連線與輸入設定。
extension AppState {
    /// The settings every save writes, whether it comes from "apply" or a connection change.
    func fillConnectionSettings(_ config: inout StoredConfigV1) {
        config.pairedPeer = expectedFingerprint
        config.inputOptions = inputOptions
        config.streamProfile = streamProfile.normalized
        if expectedFingerprint.count == 64 {
            var profile = currentProfile
            profile.layout = config.layout
            profile.names = config.displayNames ?? [:]
            deviceProfiles[expectedFingerprint] = profile
        }
        config.deviceProfiles = deviceProfiles
        config.lastAddress = remoteAddress
        config.standbyMode = standbyMode.rawValue
        config.standbyVideo = standbyVideo
        config.statusHints = statusHints
        config.automaticConnection = automaticConnection
        config.resumeControlAutomatically = resumeControlAutomatically
        config.sharedPeerInput = sharedPeerInput
        config.edgeCrossing = edgeCrossing
        config.inputMethodShortcut = inputMethodShortcut.rawValue
        config.pointerGain = pointerGain
        config.scrollGain = scrollGain
        config.sharedMouseGain = sharedMouseGain
        config.preferredMode = preferredMode
        config.peerName = String(peerDisplayName.prefix(64))
        config.clipboardSync = clipboardSync
        config.displayBindings = displayBindings
        config.receiverStableID = receiverStableID
    }
    /// The user changed the clipboard setting: save it and tell the session at once.
    func updateClipboardSync() {
        imagesRequested = false
        if !clipboardSync {
            imageAgreement = false
            fileQueue = FileQueue()
            transferNotice = ""
        }
        saveConnectionSettings()
        guard connectionState == .connected, clipboardSupported else { return }
        _ = session.clipboardEnable(clipboardSync)
        clipboard.reset()
    }
    /// Reads received files and progress; publishes only changes.
    func refreshFiles() {
        guard var next = session.files() else { return }
        if let notice = next.notice { transferNotice = notice }
        next.notice = nil
        if fileQueue != next {
            if next.files.count > fileQueue.files.count { transferNotice = "收到檔案，請確認來源再另存。" }
            fileQueue = next
        }
    }
    /// Runs with every status poll (five times a second while a session exists).
    func syncClipboard(_ snapshot: SessionSnapshot) {
        let agreed = clipboardSync && snapshot.images_enabled == true && snapshot.connectionPhase == .connected
        if imageAgreement != agreed {
            imageAgreement = agreed
            clipboard.reset()
        }
        let supported = snapshot.connectionPhase == .connected && snapshot.clipboard_supported == true
        if clipboardSupported != supported { clipboardSupported = supported }
        guard supported else {
            imagesRequested = false
            clipboardAnnounced = false
            if pendingPaste != nil || paste != PasteState() { endPaste() }
            return
        }
        if !clipboardAnnounced {
            // Once per connection. Start from now: nothing copied earlier is shared.
            clipboardAnnounced = true
            // Every new session, reconnects included, asks for images again.
            imagesRequested = false
            _ = session.clipboardEnable(clipboardSync)
            clipboard.reset()
        }
        guard clipboardSync else { return }
        if !imagesRequested {
            // One clipboard switch covers images too. The enable message above is already
            // queued, so the agent accepts this request.
            imagesRequested = true
            session.requestImages(true)
        }
        syncFilePaste()
        if imageAgreement, let wire = clipboard.localPNG() { _ = session.sendAttachment(wire) }
        if let wire = session.takeAttachment(), imageAgreement { clipboard.applyPNG(wire) }
        refreshFiles()
        if let text = clipboard.localChange() { _ = session.clipboardOffer(text) }
        if let text = session.clipboardTake() {
            clipboard.apply(text)
        }
    }
    func saveConnectionSettings(switching: Bool = false) {
        var config: StoredConfigV1
        switch store.load() {
        case .found(let found): config = found
        case .missing: config = StoredConfigV1()
        case .corrupt: return
        }
        if switching {
            config.layout = deviceProfiles[expectedFingerprint]?.layout
            config.displayNames = baselineDisplayNames
        }
        fillConnectionSettings(&config)
        do { try store.save(config) } catch { alertMessage = "連線設定保存失敗：\(error)" }
    }
    /// Held keys would come up as different keys under a new mapping, so control stops first
    /// (every held key is released), the mapping changes, and control starts again.
    func changeModifiers(_ mode: WindowsModifierMode) {
        guard mode != windowsModifiers else { return }
        let resume = controlling && connectionState == .connected
        if resume { stopControl(preservingMode: true) }
        windowsModifiers = mode
        updateInputTuning()
        if resume { startControl(activate: false) }
    }
    func updateInputTuning() {
        let tuning = InputTuning(pointer: pointerGain, scroll: scrollGain)
        pointerGain = tuning.pointer
        scrollGain = tuning.scroll
        sharedMouseGain = InputTuning.sharedGain(sharedMouseGain)
        input.sharedGain = sharedMouseGain
        input.options = inputOptions
        input.crossingSettings = edgeCrossing
        input.setTuning(tuning)
        saveConnectionSettings()
    }
}
