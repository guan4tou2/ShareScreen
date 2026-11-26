import AppKit
import SwiftUI

/// Mac 延伸模式：接收螢幕選擇、串流交易與停止。
extension AppState {
    func selectReceiver(_ id: String) {
        guard ["off", "error"].contains(videoPhase) else { return }
        receiverMonitor = id
        let stable = remoteMonitors.first(where: { $0.id == id })?.stable_id
        receiverStableID = stable.flatMap { value in
            remoteMonitors.filter { $0.stable_id == value }.count == 1 ? value : nil
        }
        saveConnectionSettings()
    }
    func startMacMode() {
        preferredMode = "mac"
        saveConnectionSettings()
        resumeAvailable = false
        refreshPermissions()
        if let monitor = remoteMonitors.first(where: { $0.id == receiverMonitor }), let stable = monitor.stable_id,
            remoteMonitors.filter({ $0.stable_id == stable }).count == 1
        {
            receiverStableID = stable
            saveConnectionSettings()
        }
        guard macModeTargetReady,
            layout.baseline == layout.working, AppState.validationError(layout.baseline) == nil,
            remoteMonitors.contains(where: { $0.id == receiverMonitor }), videoPhase == "off" || videoPhase == "error"
        else {
            videoMessage = "請先連線、載入並套用排列，再選擇接收螢幕"
            return
        }
        guard AXIsProcessTrusted() else {
            videoMessage = "請先授予輔助使用權限，再啟用 Mac 延伸模式"
            return
        }
        stopControl()
        // Ask macOS to put the virtual display where the applied arrangement has
        // the receiver, so the cursor crosses natively at the same edge.
        displayStream.alignedOrigin = blocks.first(where: { $0.id == receiverMonitor }).flatMap { receiver in
            VirtualDisplayPlacement.alignedOrigin(
                receiver: receiver,
                macs: physicalDisplays.compactMap { native in
                    blocks.first(where: { $0.id == native.block.id }).map {
                        VirtualDisplayPlacement.MacDisplay(block: $0, native: native.bounds)
                    }
                },
                size: CGSize(width: 1920, height: 1080))
        }
        do {
            try displayStream.create()
            guard let request = session.prepareStream(monitor: receiverMonitor) else {
                throw DisplayStreamEngine.StreamError.message("Windows 尚未準備好接收此螢幕")
            }
            streamRequest = request
            videoPhase = "preparing"
            videoMessage = "正在準備 Mac 延伸桌面…"
            displayStream.onError = { [weak self] message in
                guard self?.streamRequest == request else { return }
                self?.stopMacMode(resumeControl: false)
                self?.videoMessage = message
            }
        } catch {
            displayStream.stop()
            videoMessage = error.localizedDescription
            videoPhase = "error"
        }
    }
    /// Whether macOS accepted the native position that matches the arrangement.
    var virtualDisplayPlacementMessage: String {
        switch displayStream.placement {
        case "aligned": return "延伸畫面位置：與排列一致，游標由 macOS 直接跨越"
        case "detached": return "延伸畫面位置：不與 Mac 相鄰（排列中隔著 Windows 螢幕）"
        default: return "延伸畫面位置：由 macOS 決定，與排列不同；游標可能從非預期的邊緣滑入"
        }
    }
    func updateVideo(_ snapshot: VideoSnapshot?) {
        guard let snapshot else { return }
        guard let request = streamRequest else { return }
        guard request == snapshot.stream_id else { return }
        if snapshot.phase == "ready" && !streamStarting {
            streamStarting = true
            guard let sender = session.videoSender(stream: request) else {
                stopMacMode(resumeControl: false)
                videoMessage = "影像通道建立失敗"
                return
            }
            displayStream.onFrame = { data, frame in sender.send(data, frame: frame) }
            // A receiver that draws the cursor itself gets it on the control channel,
            // so it must not also be captured into the video.
            displayStream.capturesCursor = snapshot.cursor_overlay != true
            Task { @MainActor [weak self] in
                guard let self, self.streamRequest == request else { return }
                do { try await self.displayStream.start() } catch {
                    if self.streamRequest == request {
                        self.stopMacMode(resumeControl: false)
                        self.videoMessage = error.localizedDescription
                    }
                }
            }
        }
        if snapshot.phase == "active" && videoPhase != "active" {
            videoPhase = "active"
            videoMessage = "所選螢幕已顯示 Mac 延伸桌面"
            startCursorOverlay(enabled: snapshot.cursor_overlay == true)
            startControl()
            if !controlling {
                stopMacMode(resumeControl: false)
                videoMessage = "輸入路由無法啟用，已恢復 Windows：" + connectionMessage
            }
        } else if snapshot.phase == "error" || snapshot.phase == "off" {
            stopCursorOverlay()
            stopControl()
            displayStream.stop()
            displayStream.onFrame = nil
            videoPhase = snapshot.phase
            videoMessage = snapshot.error ?? "Windows 模式"
            streamRequest = nil
            streamStarting = false
            let resume = resumeWindowsControl && snapshot.phase == "off" && connectionState == "connected"
            resumeWindowsControl = false
            if resume { startControl() }
        } else if videoPhase != "active" {
            videoPhase = snapshot.phase
        }
    }
    func startCursorOverlay(enabled: Bool) {
        stopCursorOverlay()
        guard enabled, displayStream.displayID != 0 else { return }
        let sender = CursorOverlaySender(displayID: displayStream.displayID)
        sender.sendPosition = { [weak self] position, visible in
            self?.session.streamCursor(position, visible: visible) ?? false
        }
        sender.sendPicture = { [weak self] picture in self?.session.streamCursorPicture(picture) ?? false }
        sender.start()
        sender.suspended = remoteOwnership
        cursorOverlay = sender
        input.onMacPointer = { [weak sender] location in sender?.update(location: location) }
    }
    func stopCursorOverlay() {
        input.onMacPointer = nil
        cursorOverlay?.stop()
        cursorOverlay = nil
    }
    var cursorOverlayMessage: String {
        cursorOverlay != nil ? "游標：由 Windows 端即時繪製，不受影像幀率限制" : "游標：錄在影像內（Windows 端版本不支援即時游標）"
    }
    func stopMacMode(resumeControl: Bool = true) {
        guard streamRequest != nil || displayStream.displayID != 0 else { return }
        stopCursorOverlay()
        resumeWindowsControl = resumeControl && controlling && videoPhase == "active"
        stopControl()
        session.stopStream()
        displayStream.stop()
        displayStream.onFrame = nil
        streamStarting = false
        videoPhase = "stopping"
        videoMessage = "正在恢復 Windows 桌面…"
    }
}
