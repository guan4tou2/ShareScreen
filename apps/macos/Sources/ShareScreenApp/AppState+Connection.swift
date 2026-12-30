import AppKit
import SwiftUI

/// 連線：開啟／輪詢／中斷 session、探索、路徑檢查與有界復原。
extension AppState {
    /// Opening reads this Mac's pairing identity from the keychain. After an update macOS can ask
    /// the person to allow that; the session waits until they answer.
    static func keychainWaitMessage(openingFor seconds: TimeInterval) -> String? {
        seconds >= 3 ? "正在等待 macOS 允許讀取配對身分。如果看到鑰匙圈對話框，請輸入 Mac 登入密碼並按「永遠允許」" : nil
    }
    func connect() {
        guard hostReceiver.phase != "connected" else {
            connectionMessage = "另一台電腦正在控制這台 Mac，請先停止"
            return
        }
        guard !remoteAddress.trimmingCharacters(in: .whitespaces).isEmpty else {
            connectionMessage = "請先尋找裝置，或輸入對方顯示的區網位址"
            return
        }
        disconnect()
        connectionRetries = 2
        if expectedFingerprint.count == 64 { routeFingerprint = expectedFingerprint }
        openConnection(address: remoteAddress.trimmingCharacters(in: .whitespaces))
        // A remembered address can be stale (a cable that is unplugged, a new Wi-Fi lease). Look for
        // the same paired device meanwhile so a failed attempt can move to where it is now.
        if automaticConnection || routeFingerprint != nil { findWindows() }
    }
    private func openConnection(address: String) {
        // One direction at a time: an outgoing attempt ends standby, never a session in progress.
        guard hostReceiver.phase != "connected" else { return }
        if hostReceiver.standby { hostReceiver.stop() }
        attemptedAddress = address
        session.connect(address: address)
        connectionState = .connecting
        connectionMessage = "正在驗證對方身分…"
        if statusTimer == nil {
            let timer = Timer(timeInterval: 0.2, repeats: true) { [weak self] _ in self?.pollConnection() }
            RunLoop.main.add(timer, forMode: .common)
            statusTimer = timer
        }
    }
    /// One reconnection step. With the paired computer's fingerprint, every candidate is probed at
    /// once (wired first) and only the winner gets a session; a round in which none answers waits
    /// a second for the next. Without a fingerprint, candidates are tried one by one.
    private func advanceRecovery() {
        if let race = recoveryRace {
            guard let result = race.status(), result.state != "checking" else { return }
            recoveryRace = nil
            recoveryCandidates = LinkCandidate.afterRound(recoveryCandidates, raced: recoveryRound)
            if result.ok == true, let winner = result.address,
                let candidate = recoveryRound.first(where: { $0.address == winner })
            {
                ConnectionLog.logger.notice(
                    "race won kind=\(candidate.adapter.kind, privacy: .public) wired=\(candidate.wired, privacy: .public) of=\(self.recoveryRound.count, privacy: .public)"
                )
                openConnection(address: winner)
            } else {
                ConnectionLog.logger.notice(
                    "race lost of=\(self.recoveryRound.count, privacy: .public) left=\(self.recoveryCandidates.count, privacy: .public)"
                )
                nextAttempt = Date().addingTimeInterval(1)
            }
            recoveryRound = []
            return
        }
        let expected = routeFingerprint ?? expectedFingerprint
        let round = LinkCandidate.raceRound(recoveryCandidates)
        if expected.count == 64, let race = session.linkRace(round, fingerprint: expected) {
            recoveryRace = race
            recoveryRound = round
            return
        }
        let candidate = recoveryCandidates.removeFirst()
        ConnectionLog.logger.notice(
            "attempt kind=\(candidate.adapter.kind, privacy: .public) linkLocal=\(candidate.address.hasPrefix("169.254.") || candidate.address.lowercased().hasPrefix("fe80"), privacy: .public) left=\(self.recoveryCandidates.count, privacy: .public)"
        )
        openConnection(address: candidate.address)
    }
    func pollConnection() {
        input.validateAvailability()
        updateSharedPointer()
        if recoveryActive && Date() > recoveryDeadline {
            ConnectionLog.logger.notice("recovery deadline passed")
            disconnect()
            connectionMessage = "重新連線已逾時，請確認對方的共享服務與線路"
            linkMessage = connectionMessage
            return
        }
        if Date().timeIntervalSince(lastNetworkRead) > 5 { refreshNetwork() }
        if recoveryActive && connectionState != .connecting && connectionState != .connected {
            if Date() > recoveryDeadline || recoveryCandidates.isEmpty {
                ConnectionLog.logger.notice("recovery out of candidates")
                recoveryActive = false
                statusTimer?.invalidate()
                statusTimer = nil
                linkMessage = "未找到可用連線；請確認線路與對方的共享服務，再手動連線"
                return
            }
            if Date() >= nextAttempt { advanceRecovery() }
            return
        }
        pollLinkProbe()
        if recoveryActive && connectionState == .reconnecting { return }
        if session.isOpening {
            if let since = session.openingSince,
                let wait = Self.keychainWaitMessage(openingFor: Date().timeIntervalSince(since)),
                connectionMessage != wait
            {
                connectionMessage = wait
            }
            return
        }
        guard let snapshot = session.status() else {
            let reason = session.openError
            disconnect()
            connectionState = .error
            connectionMessage = reason ?? "連線狀態讀取失敗"
            ConnectionLog.logger.notice(
                "open failed \(String((reason ?? "status").prefix(while: { $0 != ":" })), privacy: .public)")
            return
        }
        updateConnection(snapshot)
        if connectionState == snapshot.connectionPhase { syncClipboard(snapshot) }
    }
    func updateConnection(_ snapshot: SessionSnapshot) {
        let previousState = connectionState
        if snapshot.connectionPhase == .connected, let expected = routeFingerprint,
            snapshot.peer_fingerprint != expected
        {
            disconnect()
            recoveryBlocked = true
            connectionMessage = "新路徑的電腦身分不同，已停止連線"
            linkMessage = connectionMessage
            return
        }
        let roles = snapshot.connectionPhase == .connected ? snapshot.roles : nil
        if sessionRoles != roles { sessionRoles = roles }
        let locked = snapshot.connectionPhase == .connected && snapshot.peer_locked == true
        if locked != peerLocked {
            peerLocked = locked
            ConnectionLog.logger.notice(
                "peer locked=\(locked, privacy: .public) controlling=\(self.controlling, privacy: .public) video=\(self.videoPhase.rawValue, privacy: .public) resume=\(self.resumeAfterUnlock, privacy: .public)"
            )
            if locked {
                unlockResumeDeadline = nil
                resumeAfterUnlock = controlling || videoPhase == .active
                if videoPhase == .active { stopMacMode(resumeControl: false) }
                if controlling { stopControl() }
                connectionMessage = "\(peerName)已鎖定：鍵鼠與畫面暫停，剪貼簿照常。" + (resumeAfterUnlock ? "解鎖後自動恢復鍵鼠控制。" : "")
            } else if snapshot.connectionPhase == .connected {
                connectionMessage = "\(peerName)已解鎖"
                if resumeAfterUnlock {
                    resumeAfterUnlock = false
                    // Screens and the arrangement can settle a moment after an unlock: control
                    // resumes once they are ready (resumeAfterUnlockIfReady).
                    unlockResumeDeadline = Date().addingTimeInterval(15)
                }
            } else {
                resumeAfterUnlock = false
                unlockResumeDeadline = nil
            }
        }
        defer { continueConnectAndControl() }
        if connectionState != snapshot.connectionPhase {
            connectionState = snapshot.connectionPhase
            if snapshot.connectionPhase == .disconnected && !recoveryActive {
                DispatchQueue.main.async { [weak self] in self?.resumeStandby() }
            }
        }
        if videoSupported != (snapshot.video_supported ?? false) { videoSupported = snapshot.video_supported ?? false }
        updateVideo(
            snapshot.video,
            allowRetry: snapshot.connectionPhase == .connected && previousState == .connected
                && snapshot.peer_fingerprint == routeFingerprint && snapshot.monitors == remoteMonitors
                && !recoveryActive && !checkingLink)
        // The bit rate follows the link every half second, faster than the screen redraws.
        if videoPhase == .active && Date().timeIntervalSince(lastAdapt) >= 0.5 {
            displayStream.adapt(
                rtt: (snapshot.network?.rtt_age_ms ?? UInt64.max) <= 15000 ? snapshot.network?.rtt_ms : nil,
                writtenFPS: snapshot.network?.video_written_fps, writeMS: snapshot.network?.video_write_ms,
                queueMS: snapshot.network?.video_queue_ms, performance: displayStream.performance)
            lastAdapt = Date()
        }
        if previousState != snapshot.connectionPhase || Date().timeIntervalSince(lastNetworkPublication) >= 1 {
            networkSnapshot = snapshot.network
            let performance = displayStream.performance
            if pointerRoutingStats != input.routingStats { pointerRoutingStats = input.routingStats }
            if streamPerformance != performance { streamPerformance = performance }
            lastNetworkPublication = Date()
            telemetry.send()
        }
        if snapshot.connectionPhase == .connected {
            connectionRetries = 0
            if previousState != .connected && !recoveryActive { linkMessage = "已建立安全連線；下方會標示目前使用的網路介面" }
            if let mismatch = VersionPolicy.mismatch(peer: snapshot.peer_app_version) {
                disconnect()
                connectionMessage = mismatch
                return
            }
            if peerAppVersion != snapshot.peer_app_version { peerAppVersion = snapshot.peer_app_version }
            if peerPlatform != snapshot.peer_platform { peerPlatform = snapshot.peer_platform }
            if snapshot.peer_fingerprint == expectedFingerprint,
                let name = Self.adoptedName(current: peerDisplayName, reported: snapshot.peer_display_name)
            {
                peerDisplayName = name
                saveConnectionSettings()
            }
            if peerVideoCaps != snapshot.peer_video_caps { peerVideoCaps = snapshot.peer_video_caps }
            routeFingerprint = snapshot.peer_fingerprint
            if let saved = receiverStableID, let match = snapshot.monitors.first(where: { $0.stable_id == saved }),
                snapshot.monitors.filter({ $0.stable_id == saved }).count == 1, receiverMonitor != match.id
            {
                receiverMonitor = match.id
            }
            let external = snapshot.monitors.filter { $0.is_internal == false }
            if external.count == 1 && !snapshot.monitors.contains(where: { $0.id == receiverMonitor }) {
                receiverMonitor = external[0].id
            }
            if let report = snapshot.network?.remote { knownNetwork = report }
            if recoveryActive {
                ConnectionLog.logger.notice("recovered")
                recoveryActive = false
                recoveryCandidates = []
                recoveryRace = nil
                recoveryRound = []
                resumeAvailable = !peerClipboardOnly
                remoteAddress = attemptedAddress
                saveConnectionSettings()
                linkMessage = peerClipboardOnly ? "已恢復連線；對方只開放剪貼簿" : "已重新建立加密連線。鍵鼠與\(WorkspaceUI.macMode)已停止，請確認後重新啟用"
            }
            if previousState != .connected || remoteMonitors != snapshot.monitors {
                connectionMessage = "已建立加密連線；對方回報 \(snapshot.monitors.count) 台螢幕"
            }
            if remoteMonitors != snapshot.monitors {
                stopControl()
                remoteMonitors = snapshot.monitors
                if layout.working == layout.baseline {
                    let previous = blocks.sorted { $0.id < $1.id }
                    loadRemoteLayout()
                    let current = blocks.sorted { $0.id < $1.id }
                    if previous.count == current.count
                        && zip(previous, current).allSatisfy({ a, b in
                            a.id == b.id && a.x == b.x && a.y == b.y && a.width == b.width && a.height == b.height
                                && a.ppi == b.ppi && a.dell == b.dell
                        }) && Self.validationError(layout.working) == nil
                    {
                        layout.commit()
                        statusMessage = "已恢復原本的螢幕排列"
                        resumeAvailable = true
                    } else if previousState != .connected, remoteLayoutRestored,
                        Self.validationError(layout.working) == nil
                    {
                        // The same screens as last time (by stable id): use the saved arrangement
                        // without asking for "套用" again.
                        apply()
                        if layout.working == layout.baseline {
                            statusMessage = "螢幕與上次相同，已套用保存的排列"
                        }
                    } else if previousState != .connected,
                        Self.appliesDefaultLayout(
                            saved: deviceProfiles[expectedFingerprint]?.layout, working: layout.working, demo: demoMode)
                    {
                        apply()
                        if layout.working == layout.baseline {
                            statusMessage = "已把\(peerName)的螢幕放在 Mac 右側，可到「\(WorkspaceUI.displays)」頁調整"
                        }
                    }
                }
            }
            if let action = snapshot.workspace_request, action != 0 { handleWorkspaceRequest(action) }
            resumeIfChosen()
            resumeAfterUnlockIfReady()
        } else {
            // Decided at the moment the connection drops, from what was running then.
            if previousState == .connected {
                resumeAfterDrop = controlling || videoPhase == .active
                ConnectionLog.logger.notice(
                    "drop error=\(String((snapshot.error ?? "").prefix(while: { $0 != ":" }).prefix(40)), privacy: .public) state=\(snapshot.state, privacy: .public) controlling=\(self.controlling, privacy: .public) video=\(self.videoPhase.rawValue, privacy: .public) retryable=\(RecoveryPolicy.retryable(snapshot.error), privacy: .public)"
                )
            }
            clearWorkspaceAccess()
            stopControl()
            remoteMonitors = []
            connectionMessage = snapshot.error ?? (snapshot.connectionPhase == .connecting ? "正在連線…" : "連線已中斷")
            if snapshot.connectionPhase == .error || snapshot.connectionPhase == .disconnected {
                if recoveryActive {
                    ConnectionLog.logger.notice(
                        "attempt failed error=\(String((snapshot.error ?? "").prefix(while: { $0 != ":" }).prefix(40)), privacy: .public)"
                    )
                }
                stopMacMode(resumeControl: false)
                stopCursorOverlay()
                displayStream.stop()
                displayStream.onFrame = nil
                streamRequest = nil
                streamStarting = false
                resumeWindowsControl = false
                restartStreamAfterStop = false
                videoPhase = .off
                videoMessage = WorkspaceUI.windowsMode
                deniedUntil[attemptedAddress] = Date().addingTimeInterval(30)
                if !RecoveryPolicy.retryable(snapshot.error) {
                    recoveryBlocked = true
                    recoveryActive = false
                    recoveryCandidates = []
                    recoveryRace = nil
                    recoveryRound = []
                    connectionRetries = 0
                    statusTimer?.invalidate()
                    statusTimer = nil
                    linkMessage = "自動恢復已停止；請核對電腦身分與安全狀態，再手動連線"
                } else if recoveryActive {
                    nextAttempt = Date().addingTimeInterval(1)
                } else if connectionRetries > 0, RecoveryPolicy.retryable(snapshot.error),
                    NetworkEndpoint(attemptedAddress) != nil
                {
                    let count = connectionRetries
                    connectionRetries = 0
                    let candidate = LinkCandidate(
                        address: attemptedAddress,
                        adapter: NetworkAdapter(
                            id: "remembered", name: WorkspaceUI.pairedDevices, kind: "other", up: true, addresses: [],
                            link_speed_bps: nil))
                    // The identity is pinned, so a discovered address can only reach the paired device.
                    let alternatives =
                        routeFingerprint != nil
                        ? discoveredWindows.filter { $0.fingerprint == routeFingerprint }.flatMap {
                            $0.preferredAddresses(local: localNetwork)
                        }.filter { $0 != attemptedAddress && deniedUntil[$0, default: .distantPast] < Date() }.map {
                            LinkCandidate(address: $0, adapter: candidate.adapter)
                        } : []
                    scheduleReconnect(
                        Array(alternatives.prefix(4)) + Array(repeating: candidate, count: count), automatic: false)
                } else if automaticConnection && previousState == .connected, let knownNetwork,
                    routeFingerprint != nil, RecoveryPolicy.retryable(snapshot.error)
                {
                    let candidates = LinkCandidate.retryOrder(
                        LinkCandidate.available(knownNetwork), failed: attemptedAddress, denied: deniedUntil,
                        local: localNetwork)
                    scheduleReconnect(candidates, automatic: true)
                } else {
                    statusTimer?.invalidate()
                    statusTimer = nil
                }
            }
        }
        // Moving to a cable reconnects, which stops control and the extended desktop: wait until
        // neither runs.
        if snapshot.connectionPhase == .connected, automaticConnection, !checkingLink, !controlling, videoPhase == .off,
            Date().timeIntervalSince(lastProbe) > 30,
            let report = snapshot.network?.remote, snapshot.network?.report_age_ms ?? UInt64.max < 15_000
        {
            let current = report.adapter(endpoint: snapshot.network?.peer_endpoint)
            let currentWired =
                current.map { ["ethernet", "thunderbolt"].contains($0.kind) } == true
                && localNetwork.wiredEndpoint(snapshot.network?.local_endpoint)
            if !currentWired,
                let candidate = LinkCandidate.available(report).first(where: {
                    $0.priority == 0 && $0.address != snapshot.network?.peer_endpoint
                        && deniedUntil[$0.address, default: .distantPast] < Date()
                        && localNetwork.likelyReachable($0.address)
                })
            {
                checkLink(candidate, automatic: true)
            }
        }
    }
    /// "連線並控制": connect, then start control once ready (within 15 s of the click).
    func connectAndControl() {
        connect()
        controlAfterConnect = connectionState == .connecting ? Date() : nil
    }
    /// Called on every poll: starts the control the person asked for, or gives up on it.
    func continueConnectAndControl() {
        guard let asked = controlAfterConnect else { return }
        if connectionState == .disconnected || connectionState == .error || controlling
            || Date().timeIntervalSince(asked) > 15
        {
            controlAfterConnect = nil
            return
        }
        if connectionState == .connected && arrangementReady && accessibilityGranted && videoPhase.isIdle {
            controlAfterConnect = nil
            startControl()
        }
    }
    func disconnect() {
        ConnectionLog.logger.notice("disconnect")
        controlAfterConnect = nil
        clearWorkspaceAccess()
        imagesRequested = false
        imageAgreement = false
        fileQueue = FileQueue()
        transferNotice = ""
        endPaste()
        hostReceiver.stop()
        receiverVisible = false
        // Back to standby once this call has finished (a connect() that follows keeps it off).
        DispatchQueue.main.async { [weak self] in self?.resumeStandby() }
        // The next connection announces the clipboard setting again.
        clipboardAnnounced = false
        if clipboardSupported { clipboardSupported = false }
        resumeAfterWake = false
        resumeAvailable = false
        resumeAfterDrop = false
        connectionRetries = 0
        peerAppVersion = nil
        peerPlatform = nil
        peerVideoCaps = nil
        sessionRoles = nil
        recoveryBlocked = false
        cancelQuickPair()
        discovery.stop()
        discoveryTimer?.invalidate()
        discoveryTimer = nil
        probeFromDiscovery = false
        probe = nil
        probeCandidate = nil
        checkingLink = false
        recoveryActive = false
        recoveryCandidates = []
        recoveryRace = nil
        recoveryRound = []
        knownNetwork = nil
        routeFingerprint = nil
        networkSnapshot = nil
        linkMessage = "已停止連線；自動重連也已取消"
        stopMacMode(resumeControl: false)
        stopControl()
        statusTimer?.invalidate()
        statusTimer = nil
        session.disconnect()
        connectionState = .disconnected
        remoteMonitors = []
        connectionMessage = "尚未連線"
        videoSupported = false
        streamRequest = nil
        streamStarting = false
        resumeWindowsControl = false
        restartStreamAfterStop = false
        videoPhase = .off
        videoMessage = WorkspaceUI.windowsMode
    }

    /// After an automatic reconnect, start again what was running before the drop, when the
    /// person chose that. Only for the same paired device with an unchanged arrangement (the
    /// cases that offer "continue") and never while the Mac is locked.
    /// Resumes control that a Windows lock paused, once the connection and arrangement are
    /// ready again. Gives up after 15 seconds and says so.
    func resumeAfterUnlockIfReady() {
        guard let deadline = unlockResumeDeadline else { return }
        if controlling || peerLocked {
            unlockResumeDeadline = nil
            return
        }
        let ready = arrangementReady && videoPhase.isSettled && !switchingMode
        guard ready else {
            if Date() > deadline {
                unlockResumeDeadline = nil
                ConnectionLog.logger.notice(
                    "unlock resume gave up ready=\(self.arrangementReady, privacy: .public) video=\(self.videoPhase.rawValue, privacy: .public) monitors=\(self.remoteMonitors.count, privacy: .public)"
                )
                connectionMessage = "\(peerName)已解鎖，但鍵鼠控制沒有自動恢復：請重新開始控制"
            }
            return
        }
        unlockResumeDeadline = nil
        startControl(activate: false)
        ConnectionLog.logger.notice("unlock resume controlling=\(self.controlling, privacy: .public)")
        if controlling { connectionMessage = "\(peerName)已解鎖，鍵鼠控制已恢復" }
    }

    func resumeIfChosen() {
        if resumeAfterDrop {
            let report =
                "resume check chosen=\(resumeControlAutomatically) offered=\(resumeAvailable) ready=\(arrangementReady) controlling=\(controlling) video=\(videoPhase.rawValue) switching=\(switchingMode)"
            if report != lastResumeReport {
                lastResumeReport = report
                ConnectionLog.logger.notice("\(report, privacy: .public)")
            }
        }
        guard
            ResumePolicy.resumes(
                chosen: resumeControlAutomatically, wasActive: resumeAfterDrop, offered: resumeAvailable,
                arrangementReady: arrangementReady, idle: !controlling && videoPhase == .off && !switchingMode,
                locked: ResumePolicy.screenLocked())
        else { return }
        resumeAfterDrop = false
        if preferredMode == "mac" { startMacMode() } else { startControl(activate: false) }
        linkMessage = "已重新連線並恢復" + (preferredMode == "mac" ? WorkspaceUI.macMode : "鍵鼠控制")
    }

    func findWindows() {
        // Not while this Mac accepts control or shows a pairing code: connecting would end that.
        guard !receiverVisible, hostReceiver.phase == "idle" else { return }
        refreshNetwork()
        discovery.start()
        guard discoveryTimer == nil else { return }
        let timer = Timer(timeInterval: 1, repeats: true) { [weak self] _ in
            guard let self else { return }
            if self.checkingLink && self.probeFromDiscovery {
                self.pollLinkProbe()
            } else if self.automaticConnection && !self.recoveryBlocked && !self.recoveryActive && !self.checkingLink
                && self.hostReceiver.phase == "idle" && self.connectionState.isIdle
                && Date().timeIntervalSince(self.lastProbe) > 5
            {
                self.tryDiscoveredRecovery()
            }
        }
        RunLoop.main.add(timer, forMode: .common)
        discoveryTimer = timer
    }
    func chooseDiscovered(_ device: DiscoveredWindows) {
        peerDisplayName = String(device.name.prefix(64))
        if let address = device.preferredAddress(local: localNetwork) { remoteAddress = address }
        discoveryMessage = "已選擇裝置；首次請輸入它顯示的一次性配對碼，已配對可直接連線"
    }
    private func tryDiscoveredRecovery() {
        let expected = routeFingerprint ?? expectedFingerprint
        guard !recoveryBlocked, expected.count == 64,
            let device = discoveredWindows.first(where: { $0.fingerprint == expected }),
            let address = device.preferredAddresses(local: localNetwork).first(where: {
                deniedUntil[$0, default: .distantPast] < Date()
            })
        else { return }
        routeFingerprint = expected
        lastProbe = Date()
        probe = session.discoveryProbe(address: address, fingerprint: expected)
        guard probe != nil else {
            linkMessage = "請先完成雙端配對，才能自動核對探索到的裝置"
            return
        }
        probeCandidate = LinkCandidate(
            address: address,
            adapter: NetworkAdapter(
                id: device.id, name: device.name, kind: "other", up: true, addresses: [], link_speed_bps: nil))
        automaticProbe = true
        probeFromDiscovery = true
        checkingLink = true
        linkMessage = "正在驗證探索到的對方身分…"
    }
    // SystemConfiguration can block for tens of milliseconds. Keep the event tap
    // responsive and share a single read between the session and the status view.
    func refreshNetwork(
        read: @escaping () -> NetworkInventory = LocalNetworkInventory.read, completion: (() -> Void)? = nil
    ) {
        if let completion { networkReadCallbacks.append(completion) }
        guard !networkReadPending else { return }
        networkReadPending = true
        DispatchQueue.global(qos: .utility).async { [weak self] in
            let result = read()
            DispatchQueue.main.async { [weak self] in
                guard let self else { return }
                let callbacks = self.networkReadCallbacks
                self.networkReadCallbacks.removeAll()
                self.networkReadPending = false
                self.lastNetworkRead = Date()
                if self.localNetwork != result { self.localNetwork = result }
                callbacks.forEach { $0() }
            }
        }
    }
    var linkCandidates: [LinkCandidate] { networkSnapshot?.remote.map(LinkCandidate.available) ?? [] }
    /// Paths this Mac can likely reach (and the one in use) first; the rest are usually the other
    /// computer's virtual adapters (Hyper-V, VMware) or another network.
    var groupedLinkCandidates: (likely: [LinkCandidate], other: [LinkCandidate]) {
        let current = networkSnapshot?.peer_endpoint
        let likely = linkCandidates.filter { $0.address == current || localNetwork.likelyReachable($0.address) }
        return (likely, linkCandidates.filter { candidate in !likely.contains(candidate) })
    }
    func cancelAutomaticRouting() {
        discovery.stop()
        discoveryTimer?.invalidate()
        discoveryTimer = nil
        saveConnectionSettings()
        if checkingLink && automaticProbe {
            probe = nil
            probeCandidate = nil
            checkingLink = false
        }
        if recoveryActive && recoveryAutomatic { disconnect() }
    }
    func checkLink(_ candidate: LinkCandidate, automatic: Bool = false) {
        guard connectionState == .connected, !checkingLink, linkCandidates.contains(candidate) else { return }
        probeFromDiscovery = false
        probe = session.probe(address: candidate.address)
        guard probe != nil else {
            linkMessage = "無法開始連線檢查"
            return
        }
        probeCandidate = candidate
        automaticProbe = automatic
        checkingLink = true
        lastProbe = Date()
        linkMessage = "正在核對此路徑的對方身分：\(candidate.address)"
    }
    private func pollLinkProbe() {
        guard let probe, let candidate = probeCandidate, let result = probe.status(), result.state != "checking" else {
            return
        }
        self.probe = nil
        probeCandidate = nil
        checkingLink = false
        guard result.ok == true, result.peer_fingerprint == routeFingerprint else {
            deniedUntil[candidate.address] = Date().addingTimeInterval(30)
            linkMessage = "此路徑尚不可用或身分不符；保留目前連線"
            return
        }
        let observed = result.network?.adapter(endpoint: result.address)
        let verifiedCandidate = observed.map { LinkCandidate(address: candidate.address, adapter: $0) } ?? candidate
        if automaticProbe && !probeFromDiscovery
            && !verifiedCandidate.verifiedWired(localEndpoint: result.local_endpoint, inventory: localNetwork)
        {
            deniedUntil[candidate.address] = Date().addingTimeInterval(30)
            linkMessage = "此路徑可達，但未確認兩端皆走有線；保留目前連線"
            return
        }
        if let report = result.network { knownNetwork = report }
        probeFromDiscovery = false
        scheduleReconnect(
            [verifiedCandidate] + linkCandidates.filter { $0.address != candidate.address }, automatic: automaticProbe)
    }
    func scheduleReconnect(_ candidates: [LinkCandidate], automatic: Bool) {
        // A drop has already stopped control by the time it gets here and recorded what was
        // running, so keep that record; a link change while connected records it now.
        resumeAfterDrop = resumeAfterDrop || controlling || videoPhase == .active
        ConnectionLog.logger.notice(
            "schedule reconnect candidates=\(candidates.count, privacy: .public) automatic=\(automatic, privacy: .public)"
        )
        probe = nil
        probeCandidate = nil
        checkingLink = false
        stopMacMode(resumeControl: false)
        stopControl()
        session.disconnect()
        sessionRoles = nil
        clipboardAnnounced = false
        clipboardSupported = false
        remoteMonitors = []
        networkSnapshot = nil
        videoSupported = false
        streamRequest = nil
        streamStarting = false
        resumeWindowsControl = false
        restartStreamAfterStop = false
        videoPhase = .off
        videoMessage = WorkspaceUI.windowsMode
        recoveryCandidates = Array(candidates.prefix(8))
        recoveryRace = nil
        recoveryRound = []
        recoveryDeadline = Date().addingTimeInterval(30)
        nextAttempt = Date().addingTimeInterval(0.5)
        recoveryActive = true
        recoveryAutomatic = automatic
        if statusTimer == nil {
            let timer = Timer(timeInterval: 0.2, repeats: true) { [weak self] _ in self?.pollConnection() }
            RunLoop.main.add(timer, forMode: .common)
            statusTimer = timer
        }
        connectionState = .reconnecting
        connectionMessage = "鍵鼠與串流已停止，正在重新選擇連線…"
        linkMessage = "只連向同一台已配對電腦；不重送之前的按鍵或自動恢復延伸桌面"
    }
}

enum StandbyMode: String, CaseIterable {
    /// Each computer needs an "allow" before it may control this Mac (default).
    case ask
    /// Paired computers connect without asking.
    case auto
    /// This Mac does not accept control.
    case off
}

extension AppState {
    /// Listens for paired computers when this Mac is free: not controlling, not connecting, not
    /// pairing and not already controlled. Needs Accessibility, like any control of this Mac.
    func resumeStandby() {
        guard standbyMode != .off, connectionState == .disconnected, !controlling, !recoveryActive,
            hostReceiver.phase == "idle"
        else { return }
        hostReceiver.startStandby(self)
    }
    /// Applies a changed standby setting; a session in progress keeps running and standby
    /// restarts with the setting when it ends.
    func restartStandby() {
        guard hostReceiver.phase != "connected" else {
            hostReceiver.restartAfterSession = { [weak self] in self?.restartStandby() }
            return
        }
        if hostReceiver.standby { hostReceiver.stop() }
        resumeStandby()
    }
}
