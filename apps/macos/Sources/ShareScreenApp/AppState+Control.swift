import AppKit
import SwiftUI

/// 鍵鼠控制的啟停，以及除錯用的游標軌跡錄製。
extension AppState {
    static func pointerLockMessage(locked: Bool, remote: Bool, peer: String) -> String {
        guard locked else { return "已解除游標鎖定，游標可以在兩台之間移動" }
        return "游標已鎖定在\(remote ? peer : "這台 Mac")。再按 Ctrl＋Option＋L 解除"
    }
    /// `activate`: the person started control here, so ShareScreen comes to the front. Restarts
    /// after a mode change pass false: the person may be working on the other computer.
    func startControl(activate: Bool = true) {
        guard !clipboardOnly, sessionRoles?.send_input != false else { return }
        guard !peerLocked else {
            connectionMessage = "\(peerName)已鎖定，解鎖後才能控制"
            return
        }
        resumeAvailable = false
        resumeAfterDrop = false
        refreshPermissions()
        guard connectionState == "connected", !remoteMonitors.isEmpty, layout.working == layout.baseline,
            ["off", "error", "active"].contains(videoPhase)
        else {
            connectionMessage = "請先完成連線，載入真實螢幕並套用排列"
            return
        }
        input.send = { [weak self] in self?.session.send($0) ?? false }
        input.inputMethodShortcut = inputMethodShortcut
        input.options = inputOptions
        input.crossingSettings = edgeCrossing
        input.setTuning(InputTuning(pointer: pointerGain, scroll: scrollGain))
        input.sharedGain = sharedMouseGain
        controlGeneration &+= 1
        let generation = controlGeneration
        input.onStop = { [weak self] reason, disposition in
            guard let self, self.controlGeneration == generation else { return }
            self.handleInputStop(reason: reason, disposition: disposition)
        }
        input.onRecovery = { [weak self] reason in self?.connectionMessage = reason }
        input.onNotice = { [weak self] message in self?.connectionMessage = message }
        input.onPointerLock = { [weak self] locked, remote in
            guard let self else { return }
            self.connectionMessage = Self.pointerLockMessage(locked: locked, remote: remote, peer: self.peerName)
        }
        input.onOwnership = { [weak self] remote in
            self?.remoteOwnership = remote
            // Windows types locally only while the pointer is there: tell it now.
            self?.announceSharedPointer()
            self?.cursorOverlay?.setSuspended(remote)
        }
        do {
            let physical = physicalDisplays
            var native = Dictionary(uniqueKeysWithValues: physical.map { ($0.block.id, $0.bounds) })
            let primary =
                physical.first(where: { $0.primary })?.block
                ?? blocks.first { block in !remoteMonitors.contains(where: { $0.id == block.id }) }
            // Injected test previews have no native inventory; production always has a main display.
            if physical.isEmpty, let local = blocks.first(where: { !remoteMonitors.map(\.id).contains($0.id) }) {
                native[local.id] = CGDisplayBounds(CGMainDisplayID())
            }
            if videoPhase == "active" { native[receiverMonitor] = displayStream.bounds }
            let windows = videoPhase == "active" ? remoteMonitors.filter { $0.id != receiverMonitor } : remoteMonitors
            try input.start(
                layout: layout.baseline, blocks: blocks, monitors: windows, nativeSurfaces: native,
                primaryID: primary?.id,
                physicalDisplays: Dictionary(uniqueKeysWithValues: physical.map { ($0.block.id, $0.displayID) }),
                virtualDisplayID: videoPhase == "active" ? displayStream.displayID : 0)
            controlling = true
            if rememberWorkspaceAccess && !allowWindowsModes { setWorkspaceAccess(true) }
            // Control pauses whenever another Mac app is frontmost while the pointer is on the
            // other computer. Starting from the menu bar or automatically leaves ShareScreen in
            // the background, so the first crossing would pause at once.
            if activate { NSApplication.shared.activate(ignoringOtherApps: true) }
            connectionMessage = "控制已啟用；游標跨入\(peerName)即可操作。Ctrl＋Option＋L 鎖定游標，Ctrl＋Option＋Escape 停止"
        } catch {
            controlling = false
            connectionMessage = error.localizedDescription
        }
    }

    func handleInputStop(reason: String, disposition: InputStopDisposition) {
        setWorkspaceAccess(false)
        controlling = false
        remoteOwnership = false
        connectionMessage = reason
        guard disposition == .disconnect else { return }
        let generation = controlGeneration
        // Never wait for session teardown in an event-tap callback. A queued
        // stop must not tear down a newer control lifetime or connection.
        DispatchQueue.main.async { [weak self] in
            guard let self, self.controlGeneration == generation else { return }
            self.disconnect()
            self.connectionMessage = reason
            self.linkMessage = "緊急／環境停止已取消自動重連；請手動重新連線"
        }
    }
    /// Starts an opt-in pointer trace. It ends by itself after 60 seconds and is
    /// never started automatically. Only positions and routing decisions are kept.
    func startPointerTrace() {
        guard !pointerTraceActive else { return }
        input.beginTrace(PointerTraceRecorder())
        pointerTraceActive = true
        pointerTraceMessage = "錄製中，最長 \(Int(PointerTraceRecorder.duration)) 秒；請重現游標問題"
        let timer = Timer(timeInterval: PointerTraceRecorder.duration, repeats: false) { [weak self] _ in
            self?.stopPointerTrace()
        }
        RunLoop.main.add(timer, forMode: .common)
        pointerTraceTimer = timer
    }
    func stopPointerTrace() {
        pointerTraceTimer?.invalidate()
        pointerTraceTimer = nil
        guard pointerTraceActive else { return }
        pointerTraceActive = false
        guard let recorder = input.endTrace(), !recorder.entries.isEmpty else {
            pointerTraceMessage = "沒有錄到游標事件；請先啟用鍵鼠控制再錄製"
            return
        }
        let version = Bundle.main.object(forInfoDictionaryKey: "CFBundleVersion") as? String ?? "development"
        do {
            let file = try recorder.write(directory: ConfigStore.defaultDirectory(), appVersion: version)
            pointerTraceFile = file
            pointerTraceMessage =
                "已儲存 \(recorder.entries.count) 筆" + (recorder.isFull ? "（已達上限）" : "") + "：\(file.lastPathComponent)"
        } catch {
            pointerTraceMessage = "游標軌跡儲存失敗：\(error.localizedDescription)"
        }
    }
    func stopControl(preservingMode: Bool = false) {
        if !preservingMode { setWorkspaceAccess(false) }
        controlGeneration &+= 1
        input.stop()
        if controlling && connectionState == "connected" {
            connectionMessage = "鍵鼠控制已停止；Mac 已恢復本機操作"
        }
        controlling = false
        remoteOwnership = false
    }
}

extension AppState {
    func clearWorkspaceAccess() {
        sentLayout = nil
        layoutProposal = nil
        allowWindowsModes = false
        windowsDeskRequest = false
        resumeDeskForPeer = nil
        modePointer = nil
    }
    /// Saves the choice for this device and applies it now when control is running.
    func setRememberedWorkspaceAccess(_ enabled: Bool) {
        if controlling && allowWindowsModes != enabled {
            setWorkspaceAccess(enabled)
            // The grant failed now; keep the earlier choice so the switch and the setting agree.
            if enabled && !allowWindowsModes { return }
        }
        rememberWorkspaceAccess = enabled
        saveConnectionSettings()
    }
    func setWorkspaceAccess(_ enabled: Bool) {
        if !enabled {
            if allowWindowsModes { session.deskCommand(4) }
            clearWorkspaceAccess()
            return
        }
        guard controlling, connectionState == "connected", !switchingMode, macModeTargetReady, screenCaptureGranted,
            routeFingerprint == expectedFingerprint, !expectedFingerprint.isEmpty, sessionRoles?.send_video == true
        else { return }
        allowWindowsModes = session.deskCommand(3)
        if allowWindowsModes, layout.working == layout.baseline {
            layoutRevision = UInt32.random(in: 1...UInt32.max)
            var copy = blocks
            for i in copy.indices {
                let b = blocks[i]
                copy[i] = Block(
                    id: "panel-\(i)", name: String(displayName(for: b).prefix(48)), x: b.x, y: b.y, width: b.width,
                    height: b.height, ppi: b.ppi, dell: b.dell)
            }
            if let data = try? JSONEncoder().encode(Arrangement(blocks: copy)),
                session.deskCommand(5, [layoutRevision, String(decoding: data, as: UTF8.self)])
            {
                sentLayout = layout.baseline
            }
        }
    }
    func handleWorkspaceRequest(_ action: Int) {
        guard (allowWindowsModes || action == 3), controlling, !switchingMode, routeFingerprint == expectedFingerprint,
            !expectedFingerprint.isEmpty,
            connectionState == "connected"
        else { return }
        switch action {
        case 1 where videoPhase == "active": chooseWindowsMode()
        case 2 where videoPhase != "active" && macModeTargetReady && screenCaptureGranted && accessibilityGranted:
            startMacMode()
        case 3 where deskStatus == nil: windowsDeskRequest = true
        default: break
        }
    }
    func enableDesk() {
        windowsDeskRequest = false
        input.startDesk(session) { [weak self] in self?.deskStatus = $0 }
    }
    func rememberModePointer() {
        modePointer = nil
        resumeDeskForPeer = nil
        guard controlling, let peer = routeFingerprint else { return }
        modePointer = input.capturePointer(peer: peer, layout: layout.baseline)
        if input.deskGranted { resumeDeskForPeer = peer }
    }
    func restoreModePointer() {
        defer {
            modePointer = nil
            resumeDeskForPeer = nil
        }
        guard controlling, let peer = routeFingerprint else { return }
        if let saved = modePointer, saved.peer == peer, saved.layout == layout.baseline {
            input.restorePointer(saved)
        }
        if resumeDeskForPeer == peer { enableDesk() }
    }
}

extension AppState {
    /// Label for the header stop button, or nil when nothing remote is active.
    var remoteStopLabel: String? {
        if reverseRequested && connectionState == "connected" { return "結束對方控制" }
        if controlling { return "停止控制" }
        return nil
    }
    /// Same outcome as Ctrl＋Option＋Escape: release input and return control locally.
    func stopRemoteActivity() {
        if reverseRequested {
            disconnect()
        } else if controlling {
            stopControl()
        }
    }
}
