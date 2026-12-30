import AppKit
import SwiftUI

struct StreamStartupRetry {
    let peer: String
    let monitor: RemoteMonitor
    let profile: StreamProfile
    func permits(
        _ snapshot: VideoSnapshot, phase: VideoPhase, peer: String?, monitor: RemoteMonitor?, profile: StreamProfile
    ) -> Bool {
        let startup = snapshot.error == "first-frame-timeout" && phase.isStarting
        let interrupted =
            phase == .active
            && [
                "Broken pipe (os error 32)", "video write timeout",
                "video idle timeout", "video body timeout", "Connection reset by peer (os error 54)",
            ].contains(snapshot.error ?? "")
        return snapshot.videoPhase == .error && (startup || interrupted) && self.peer.count == 64 && self.peer == peer
            && snapshot.monitor == self.monitor.id && self.monitor == monitor && self.profile == profile
    }
}

/// 延伸桌面：接收螢幕選擇、串流交易與停止。
extension AppState {
    func selectReceiver(_ id: String) {
        guard videoPhase.isSettled, id != receiverMonitor || videoPhase.isIdle else { return }
        receiverMonitor = id
        let stable = remoteMonitors.first(where: { $0.id == id })?.stable_id
        receiverStableID = stable.flatMap { value in
            remoteMonitors.filter { $0.stable_id == value }.count == 1 ? value : nil
        }
        saveConnectionSettings()
        restartStreamIfLive()
    }
    /// A setting of the running extended desktop changed: stop it the usual way (input is
    /// released first), then start it again with the new setting once it has stopped.
    func restartStreamIfLive() {
        guard videoPhase == .active, preferredMode == "mac" else { return }
        restartStreamAfterStop = true
        stopMacMode(resumeControl: true)
        videoMessage = "正在套用新設定，延伸桌面即將重新開始…"
    }
    func startMacMode() { beginMacMode(retrying: false) }

    private func beginMacMode(retrying: Bool) {
        guard sessionRoles?.send_video != false else { return }
        preferredMode = "mac"
        saveConnectionSettings()
        resumeAvailable = false
        resumeAfterDrop = false
        refreshPermissions()
        if let monitor = remoteMonitors.first(where: { $0.id == receiverMonitor }), let stable = monitor.stable_id,
            remoteMonitors.filter({ $0.stable_id == stable }).count == 1
        {
            receiverStableID = stable
            saveConnectionSettings()
        }
        guard macModeTargetReady,
            layout.baseline == layout.working, AppState.validationError(layout.baseline) == nil,
            remoteMonitors.contains(where: { $0.id == receiverMonitor }), videoPhase.isIdle
        else {
            videoMessage = "請先連線、載入並套用排列，再選擇接收螢幕"
            return
        }
        guard AXIsProcessTrusted() else {
            videoMessage = "請先授予輔助使用權限，再啟用延伸桌面"
            return
        }
        if !retrying {
            lastCodecFailure = nil
            codecFallbacks = streamProfile.normalized.limited(wireless: wirelessRoute)
                .candidates(
                    receiver: peerVideoCaps,
                    screen: remoteMonitors.first(where: { $0.id == receiverMonitor }).map {
                        CGSize(width: Double($0.width), height: Double($0.height))
                    },
                    // Sharp text needs a link known to be wired: 4:4:4 needs a quarter more bit rate.
                    wired: networkSnapshot != nil && !wirelessRoute)
            retryLocalEncoder = false
        }
        let profile = codecFallbacks.isEmpty ? displayStream.profile : codecFallbacks.removeFirst()
        guard peerVideoCaps?.allows(profile) == true else {
            videoMessage = "\(peerName)不支援這種畫面格式。請更新\(peerName)的 ShareScreen，或改用較低的畫質"
            return
        }
        if !retrying {
            startupBegan = DispatchTime.now().uptimeNanoseconds
            startupElapsedMS = nil
        }
        startupRetried = retrying
        displayStream.profile = profile
        displayStream.receiverAsksForKeyFrames = peerPlatform == "windows"
        if !retrying { rememberModePointer() }
        stopControl(preservingMode: true)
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
                size: profile.points)
        }
        do {
            if displayStream.displayID == 0 { try displayStream.create() }
            guard let request = session.prepareStream(monitor: receiverMonitor, profile: profile) else {
                throw DisplayStreamEngine.StreamError.message("接收端尚未準備好接收此螢幕")
            }
            streamRequest = request
            startupRetry = nil
            if let peer = routeFingerprint,
                let target = remoteMonitors.first(where: { $0.id == receiverMonitor })
            {
                startupRetry = StreamStartupRetry(peer: peer, monitor: target, profile: streamProfile.normalized)
            }
            videoPhase = .preparing
            videoMessage = retrying ? "正在重試 \(profile.label)…" : "正在準備延伸桌面…"
            displayStream.onError = { [weak self] message in
                guard self?.streamRequest == request else { return }
                if let self, !self.codecFallbacks.isEmpty, self.videoPhase != .active,
                    message.contains("編碼") || message.contains("影像傳輸")
                {
                    self.retryLocalEncoder = true
                    self.session.stopStream()
                    self.videoPhase = .stopping
                    return
                }
                self?.stopMacMode(resumeControl: false)
                self?.videoMessage = message
            }
        } catch {
            setWorkspaceAccess(false)
            displayStream.stop()
            videoMessage = error.localizedDescription
            videoPhase = .error
        }
    }
    /// Whether macOS accepted the native position that matches the arrangement.
    var virtualDisplayPlacementMessage: String {
        switch displayStream.placement {
        case "aligned": return "延伸畫面位置：與排列一致，游標由本機系統直接跨越"
        case "detached": return "延伸畫面位置：不與 Mac 相鄰（排列中隔著對方螢幕）"
        default: return "延伸畫面位置：由 macOS 決定，與排列不同；游標可能從非預期的邊緣滑入"
        }
    }
    func updateVideo(_ snapshot: VideoSnapshot?, allowRetry: Bool = false) {
        guard let snapshot else { return }
        guard let request = streamRequest else { return }
        guard request == snapshot.stream_id else { return }
        if videoPhase == .stopping && !snapshot.videoPhase.isIdle { return }
        if snapshot.videoPhase == .ready && !streamStarting {
            streamStarting = true
            guard let sender = session.videoSender(stream: request) else {
                stopMacMode(resumeControl: false)
                videoMessage = "影像通道建立失敗"
                return
            }
            displayStream.writable = { sender.ready }
            displayStream.refreshRequested = { sender.takeRefresh() }
            displayStream.onFrame = { data, frame in sender.send(data, frame: frame) }
            // A receiver that draws the cursor itself gets it on the control channel,
            // so it must not also be captured into the video.
            displayStream.capturesCursor = snapshot.cursor_overlay != true
            streamTask = Task { @MainActor [weak self] in
                guard let self, !Task.isCancelled, self.streamRequest == request else { return }
                do { try await self.displayStream.start() } catch {
                    if !Task.isCancelled && self.streamRequest == request {
                        if !self.codecFallbacks.isEmpty && error.localizedDescription.contains("編碼") {
                            self.retryLocalEncoder = true
                            self.session.stopStream()
                            self.videoPhase = .stopping
                            return
                        }
                        self.stopMacMode(resumeControl: false)
                        self.videoMessage = error.localizedDescription
                    }
                }
            }
        }
        if snapshot.videoPhase == .active && videoPhase != .active {
            // Keep the original identity, monitor and profile for one video-only recovery.
            codecFallbacks = []
            if let began = startupBegan {
                startupElapsedMS = (DispatchTime.now().uptimeNanoseconds - began) / 1_000_000
            }
            videoPhase = .active
            notify(.extendedDesktop(on: true))
            videoMessage = "所選螢幕已顯示延伸桌面"
            startCursorOverlay(enabled: snapshot.cursor_overlay == true)
            startControl(activate: false)
            if controlling { restoreModePointer() }
            if !controlling {
                stopMacMode(resumeControl: false)
                videoMessage = "輸入路由無法啟用，已恢復\(WorkspaceUI.windowsMode)：" + connectionMessage
            }
        } else if snapshot.videoPhase.isIdle {
            let fallback =
                !codecFallbacks.isEmpty
                && (retryLocalEncoder || (snapshot.videoPhase == .error && videoPhase.isStarting))
                && startupRetry?.peer == routeFingerprint
                && startupRetry?.monitor == remoteMonitors.first(where: { $0.id == receiverMonitor })
                && startupRetry?.profile == streamProfile.normalized
            retryLocalEncoder = false
            let retry =
                allowRetry && preferredMode == "mac"
                && (fallback
                    || (!startupRetried
                        && startupRetry?.permits(
                            snapshot, phase: videoPhase, peer: routeFingerprint,
                            monitor: remoteMonitors.first { $0.id == receiverMonitor },
                            profile: streamProfile.normalized)
                            == true))
            if retry && videoPhase == .active {
                startupBegan = DispatchTime.now().uptimeNanoseconds
                rememberModePointer()
            }
            cancelStreamStartup()
            stopCursorOverlay()
            stopControl(preservingMode: retry || resumeWindowsControl)
            // Keep the registered display throughout codec fallback. CoreGraphics
            // otherwise reports the old virtual screen as physical until teardown finishes.
            displayStream.stop(keepDisplay: retry)
            displayStream.onFrame = nil
            videoPhase = snapshot.videoPhase
            videoMessage = snapshot.error ?? WorkspaceUI.windowsMode
            streamRequest = nil
            streamStarting = false
            let resume = resumeWindowsControl && snapshot.videoPhase == .off && connectionState == .connected
            resumeWindowsControl = false
            if retry {
                lastCodecFailure = displayStream.profile.label + "，" + (snapshot.error ?? "無法啟動編碼器")
                beginMacMode(retrying: true)
                if streamRequest == nil {
                    displayStream.stop()
                    clearWorkspaceAccess()
                }
            } else if resume {
                startControl(activate: false)
                restoreModePointer()
            } else {
                clearWorkspaceAccess()
            }
            if restartStreamAfterStop && !retry {
                restartStreamAfterStop = false
                if snapshot.videoPhase == .off && connectionState == .connected { startMacMode() }
            }
        } else if videoPhase != .active && videoPhase != snapshot.videoPhase {
            videoPhase = snapshot.videoPhase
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
        cursorOverlay != nil ? "游標：由接收端即時繪製，不受影像幀率限制" : "游標：錄在影像內（接收端版本不支援即時游標）"
    }
    private func cancelStreamStartup() {
        startupRetry = nil
        streamTask?.cancel()
        streamTask = nil
    }
    func stopMacMode(resumeControl: Bool = true) {
        codecFallbacks = []
        retryLocalEncoder = false
        cancelStreamStartup()
        guard streamRequest != nil || displayStream.displayID != 0 else { return }
        stopCursorOverlay()
        if videoPhase == .active { notify(.extendedDesktop(on: false)) }
        resumeWindowsControl = resumeControl && controlling && videoPhase == .active
        if resumeWindowsControl { rememberModePointer() }
        stopControl(preservingMode: resumeWindowsControl)
        session.stopStream()
        displayStream.stop()
        displayStream.onFrame = nil
        streamStarting = false
        videoPhase = .stopping
        videoMessage = "正在恢復 Windows 桌面…"
    }
}
