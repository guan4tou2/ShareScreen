import AppKit
import SwiftUI

struct StreamStartupRetry {
    let peer: String
    let monitor: RemoteMonitor
    let profile: StreamProfile
    func permits(
        _ snapshot: VideoSnapshot, phase: String, peer: String?, monitor: RemoteMonitor?, profile: StreamProfile
    ) -> Bool {
        snapshot.phase == "error" && snapshot.error == "first-frame-timeout"
            && ["preparing", "ready"].contains(phase) && self.peer.count == 64 && self.peer == peer
            && snapshot.monitor == self.monitor.id && self.monitor == monitor && self.profile == profile
    }
}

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
    func startMacMode() { beginMacMode(retrying: false) }

    private func beginMacMode(retrying: Bool) {
        guard !clipboardOnly, sessionRoles?.send_video != false else { return }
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
        let profile = streamProfile.normalized
        guard profile.compatible(peerAppVersion) else {
            videoMessage = "請更新接收端至 0.13.0 或在設定恢復相容畫質"
            return
        }
        if !retrying {
            startupBegan = DispatchTime.now().uptimeNanoseconds
            startupElapsedMS = nil
        }
        startupRetried = retrying
        displayStream.profile = profile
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
                size: CGSize(width: profile.width, height: profile.height))
        }
        do {
            try displayStream.create()
            guard let request = session.prepareStream(monitor: receiverMonitor, profile: profile) else {
                throw DisplayStreamEngine.StreamError.message("Windows 尚未準備好接收此螢幕")
            }
            streamRequest = request
            startupRetry = nil
            if !retrying, let peer = routeFingerprint,
                let target = remoteMonitors.first(where: { $0.id == receiverMonitor })
            {
                startupRetry = StreamStartupRetry(peer: peer, monitor: target, profile: profile)
            }
            videoPhase = "preparing"
            videoMessage = retrying ? "正在重新建立延伸畫面（1/1）…" : "正在準備 Mac 延伸桌面…"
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
    func updateVideo(_ snapshot: VideoSnapshot?, allowRetry: Bool = false) {
        guard let snapshot else { return }
        guard let request = streamRequest else { return }
        guard request == snapshot.stream_id else { return }
        if videoPhase == "stopping" && !["off", "error"].contains(snapshot.phase) { return }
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
            streamTask = Task { @MainActor [weak self] in
                guard let self, !Task.isCancelled, self.streamRequest == request else { return }
                do { try await self.displayStream.start() } catch {
                    if !Task.isCancelled && self.streamRequest == request {
                        self.stopMacMode(resumeControl: false)
                        self.videoMessage = error.localizedDescription
                    }
                }
            }
        }
        if snapshot.phase == "active" && videoPhase != "active" {
            startupRetry = nil
            if let began = startupBegan {
                startupElapsedMS = (DispatchTime.now().uptimeNanoseconds - began) / 1_000_000
            }
            videoPhase = "active"
            videoMessage = "所選螢幕已顯示 Mac 延伸桌面"
            startCursorOverlay(enabled: snapshot.cursor_overlay == true)
            startControl()
            if !controlling {
                stopMacMode(resumeControl: false)
                videoMessage = "輸入路由無法啟用，已恢復 Windows：" + connectionMessage
            }
        } else if snapshot.phase == "error" || snapshot.phase == "off" {
            let retry =
                allowRetry && preferredMode == "mac"
                && startupRetry?.permits(
                    snapshot, phase: videoPhase, peer: routeFingerprint,
                    monitor: remoteMonitors.first { $0.id == receiverMonitor }, profile: streamProfile.normalized)
                    == true
            cancelStreamStartup()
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
            if retry { beginMacMode(retrying: true) } else if resume { startControl() }
        } else if videoPhase != "active" && videoPhase != snapshot.phase {
            videoPhase = snapshot.phase
        }
    }
    func startCursorOverlay(enabled: Bool) {
        stopCursorOverlay()
        guard enabled, displayStream.displayID != 0, let channel = session.cursorChannel() else { return }
        let sender = CursorOverlaySender(displayID: displayStream.displayID, channel: channel)
        sender.start()
        sender.setSuspended(remoteOwnership)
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
    private func cancelStreamStartup() {
        startupRetry = nil
        streamTask?.cancel()
        streamTask = nil
    }
    func stopMacMode(resumeControl: Bool = true) {
        cancelStreamStartup()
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
