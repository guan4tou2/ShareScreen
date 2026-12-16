import AppKit
import SwiftUI

/// 鍵鼠控制的啟停，以及除錯用的游標軌跡錄製。
extension AppState {
    func startControl() {
        guard !clipboardOnly, sessionRoles?.send_input != false else { return }
        resumeAvailable = false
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
        input.setTuning(InputTuning(pointer: pointerGain, scroll: scrollGain))
        controlGeneration &+= 1
        let generation = controlGeneration
        input.onStop = { [weak self] reason, disposition in
            guard let self, self.controlGeneration == generation else { return }
            self.handleInputStop(reason: reason, disposition: disposition)
        }
        input.onRecovery = { [weak self] reason in self?.connectionMessage = reason }
        input.onNotice = { [weak self] message in self?.connectionMessage = message }
        input.onOwnership = { [weak self] remote in
            self?.remoteOwnership = remote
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
            connectionMessage = "控制已啟用；游標跨入 Windows 即可操作。Ctrl＋Option＋Escape 停止"
        } catch {
            controlling = false
            connectionMessage = error.localizedDescription
        }
    }

    func handleInputStop(reason: String, disposition: InputStopDisposition) {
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
    func stopControl() {
        controlGeneration &+= 1
        input.stop()
        if controlling && connectionState == "connected" {
            connectionMessage = "鍵鼠控制已停止；Mac 已恢復本機操作"
        }
        controlling = false
        remoteOwnership = false
    }
}
