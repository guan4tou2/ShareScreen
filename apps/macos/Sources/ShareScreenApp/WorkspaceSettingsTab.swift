import AppKit
import SwiftUI

/// Things a person changes now and then: names, typing, speed, permissions, updates.
struct SettingsTab: View {
    @ObservedObject var app: AppState
    @State private var loginItem = LoginItem.State.unavailable
    @State private var loginItemError: String?
    /// One page grouped by topic, as in the design; nothing hides behind sub-tabs.
    var body: some View {
        VStack(alignment: .leading, spacing: WorkspaceUI.sectionGap) {
            generalCard
            inputCard
            DashboardCard {
                SectionHeading(WorkspaceUI.displayTitle, icon: "display.2")
                if !["off", "error"].contains(app.videoPhase) {
                    Hint("切回「\(WorkspaceUI.windowsMode)」後即可調整解析度、更新率和編碼方式。")
                }
                QualitySettings(app: app)
                if app.peerPlatform == "macos" {
                    Hint("對方是 Mac：延伸桌面固定使用 1080p、30 fps、H.264 低延遲，上方畫質設定只套用到 Windows 接收端。")
                }
                Divider()
                Text("跨螢幕視窗").font(.headline)
                if NSScreen.screensHaveSeparateSpaces {
                    Hint("目前各螢幕使用獨立桌面。如需同一視窗跨兩個 Mac 畫面，請到「系統設定」的「桌面與 Dock」，在「指揮中心」關閉「顯示器具有獨立的 Spaces」，再登出並重新登入。")
                } else {
                    Hint("螢幕共用桌面。一般視窗可跨越兩個相鄰的 Mac 畫面。")
                }
            }
            DashboardCard {
                SectionHeading(WorkspaceUI.filesTitle, icon: "doc.on.clipboard")
                Toggle("與對方共用剪貼簿", isOn: $app.clipboardSync)
                    .onChange(of: app.clipboardSync) { _ in app.updateClipboardSync() }
                Hint(
                    app.connectionState == "connected" && !app.clipboardSupported
                        ? "目前的接收端版本不支援共用剪貼簿，請更新對方的 ShareScreen。"
                        : "連線期間，在一台電腦複製的文字或 PNG 圖片，可以在另一台貼上。文字上限 256 KiB，圖片 4 MiB；密碼管理工具標記為機密的內容不會傳送。"
                )
                Divider()
                FileTransferView(app: app)
            }
            permissionsCard
            installationCard
        }.toggleStyle(.switch)
    }

    private var generalCard: some View {
        DashboardCard {
            SectionHeading(WorkspaceUI.generalTitle, icon: "link")
            Toggle(
                WorkspaceUI.allowPeerModes,
                isOn: Binding(get: { app.rememberWorkspaceAccess }, set: { app.setRememberedWorkspaceAccess($0) })
            )
            .disabled(app.expectedFingerprint.isEmpty)
            Hint("只套用到目前選擇的已配對裝置。開始控制時自動允許；停止控制或斷線時暫停，下次開始控制再恢復。")
            LabeledContent("對方裝置名稱") {
                TextField("這台裝置的名稱", text: $app.peerDisplayName)
                    .onChange(of: app.peerDisplayName) { value in
                        let name = String(
                            value.filter { !$0.unicodeScalars.contains(where: { $0.value < 32 || $0.value == 127 }) }
                                .prefix(64))
                        if name != value { app.peerDisplayName = name }
                        app.saveConnectionSettings()
                    }
            }
            Toggle("自動尋找已配對裝置（有線優先）", isOn: $app.automaticConnection)
                .onChange(of: app.automaticConnection) { enabled in
                    if enabled {
                        app.saveConnectionSettings()
                        app.findWindows()
                    } else {
                        app.cancelAutomaticRouting()
                    }
                }
            Hint("睡眠喚醒或暫時斷線後，自動尋找同一台裝置。")
            Toggle("重新連線後恢復原本的控制或延伸桌面", isOn: $app.resumeControlAutomatically)
                .disabled(!app.automaticConnection)
                .onChange(of: app.resumeControlAutomatically) { _ in app.saveConnectionSettings() }
            Hint(
                app.resumeControlAutomatically
                    ? "只在斷線前正在使用、同一台已配對裝置、螢幕排列沒變且 Mac 已解鎖時恢復。按中斷連線則不會恢復。"
                    : "關閉時，重新連線後需要你按「繼續」。")
            Toggle(
                "登入時開啟 ShareScreen",
                isOn: Binding(
                    get: { loginItem == .on || loginItem == .needsApproval },
                    set: { enabled in
                        (loginItem, loginItemError) = LoginItem.set(enabled)
                    })
            )
            .disabled(loginItem == .unavailable)
            .onAppear { loginItem = LoginItem.current }
            Hint(loginItemError ?? LoginItem.hint(loginItem))
        }
    }

    private var inputCard: some View {
        DashboardCard {
            SectionHeading(WorkspaceUI.inputTitle, icon: "keyboard")
            Picker("Caps Lock／Fn 切換 Windows 中英文", selection: $app.inputMethodShortcut) {
                ForEach(InputMethodShortcut.allCases) { Text($0.title).tag($0) }
            }.disabled(app.controlling).onChange(of: app.inputMethodShortcut) { _ in app.saveConnectionSettings() }
            Hint("微軟注音使用 Shift。Fn 組合鍵與 Mac 本機輸入法維持原功能。")
            Divider()
            SpeedControls(app: app)
            Toggle(WorkspaceUI.reverseScroll, isOn: $app.invertScroll).onChange(of: app.invertScroll) { _ in
                app.updateInputTuning()
            }
            Toggle(WorkspaceUI.acceleration, isOn: $app.acceleration).onChange(of: app.acceleration) { _ in
                app.updateInputTuning()
            }
            Picker("Windows 修飾鍵", selection: $app.windowsModifiers) {
                ForEach(WindowsModifierMode.allCases, id: \.self) { mode in Text(mode.rawValue).tag(mode) }
            }.disabled(app.controlling).onChange(of: app.windowsModifiers) { _ in app.updateInputTuning() }
            if app.windowsModifiers == .shared {
                Hint("在 Windows 可用 ⌘C 或 Ctrl+C 複製，左 Option 是 Alt。回到 Mac 後維持原本快捷鍵。")
            }
            if app.controlling { Hint("請先停止鍵鼠控制再變更修飾鍵。") }
            Toggle("Windows 的滑鼠和鍵盤也能操作這個游標", isOn: $app.sharedPeerInput)
                .onChange(of: app.sharedPeerInput) { _ in app.saveConnectionSettings() }
            Hint("鍵鼠控制期間，兩台電腦共用一個游標：動哪一台的滑鼠或觸控板，就由哪一台接手，可移到任一螢幕。Windows 鍵盤在游標位於 Mac 時輸入到 Mac。需要兩台都更新到支援的版本。")
            Divider()
            Toggle("游標在螢幕角落時不跨到對方", isOn: $app.edgeCrossing.corners)
            Toggle("Mac 上有全螢幕 App 時不跨到對方", isOn: $app.edgeCrossing.fullScreen)
            Picker("跨到對方時需按住", selection: $app.edgeCrossing.modifier) {
                ForEach(EdgeCrossingGuard.Modifier.allCases) { Text($0.title).tag($0) }
            }
            Hint("被擋下時，在邊緣連推兩次（半秒內）一樣會跨過去。控制期間按 Ctrl＋Option＋L 可把游標鎖在目前那台，再按一次解除。")
        }
        .onChange(of: app.edgeCrossing) { _ in app.updateInputTuning() }
    }

    private var permissionsCard: some View {
        DashboardCard {
            HStack {
                Text("Mac 權限").font(.headline)
                Spacer()
                Button("重新檢查") { app.refreshPermissions() }
            }
            permissionRow("鍵鼠控制", detail: "用本機的鍵盤與觸控板操作對方電腦", granted: app.accessibilityGranted, capture: false)
            Divider()
            permissionRow(
                "螢幕錄製", detail: "只用於\(WorkspaceUI.macMode)：擷取新建的延伸畫面並傳到所選螢幕", granted: app.screenCaptureGranted,
                capture: true)
            if !app.accessibilityGranted || !app.screenCaptureGranted {
                DisclosureGroup("設定頁找不到 ShareScreen，或開關已開卻仍未授權？") {
                    Hint("在對應的權限頁按「加入」，選擇目前的 ShareScreen 並開啟。若舊項目已開啟卻仍被拒絕，先移除舊項目再重新加入。")
                    HStack {
                        Button("複製目前程式位置") {
                            NSPasteboard.general.clearContents()
                            NSPasteboard.general.setString(Bundle.main.bundlePath, forType: .string)
                        }
                        Hint("選擇檔案時按 ⌘⇧G 並貼上。")
                    }
                }.font(.callout)
            }
        }
    }

    private func permissionRow(_ name: String, detail: String, granted: Bool, capture: Bool) -> some View {
        HStack {
            Image(systemName: granted ? "checkmark.circle.fill" : "lock.fill")
                .foregroundStyle(granted ? Color.green : Color.orange).frame(width: 18)
            VStack(alignment: .leading, spacing: 3) {
                Text(name + (granted ? "，已授權" : "，待授權"))
                Hint(detail)
            }
            Spacer()
            Button(granted ? "查看設定" : "開啟設定") { app.openPermissionSettings(screenCapture: capture) }
        }
    }

    private var installationCard: some View {
        DashboardCard {
            HStack {
                Text("安裝與版本").font(.headline)
                Spacer()
                Text(
                    [
                        Bundle.main.object(forInfoDictionaryKey: "CFBundleShortVersionString") as? String ?? "開發版",
                        BuildLabel.text(BuildLabel.current),
                    ].compactMap { $0 }.joined(separator: "，")
                )
                .font(.caption).foregroundStyle(.secondary).textSelection(.enabled)
            }
            Label(
                InstallationContext.fixedLocation ? "已安裝在固定位置" : "目前從開發／暫存位置執行",
                systemImage: InstallationContext.fixedLocation ? "checkmark.circle" : "folder.badge.questionmark")
            if !InstallationContext.fixedLocation {
                Hint("建議把 ShareScreen 放進「應用程式」。更新會保留配對與排列。")
            }
            HStack {
                Button("顯示目前 App") { InstallationContext.showCurrent() }
                Button("開啟應用程式資料夾") { InstallationContext.showApplications() }
            }
            Divider()
            Text(app.peerVersionMessage).font(.callout)
            if let installer = Bundle.main.url(
                forResource: "ShareScreenSetup-Windows-x64", withExtension: "exe", subdirectory: "Windows")
            {
                HStack {
                    Button("顯示 Windows 安裝檔") { NSWorkspace.shared.activateFileViewerSelecting([installer]) }
                    Button("另存安裝檔到 USB／資料夾…") { InstallationContext.exportWindowsInstaller(installer) }
                }
                Hint("只在 Windows 缺少所需功能時更新。更新前先從 Windows 通知區結束舊程式；配對與排列會保留。")
            }
        }
    }
}

/// Rarely needed tools: addresses, pairing management, hardware and manual trust.
struct AdvancedTab: View {
    @ObservedObject var app: AppState
    let pairAnother: () -> Void
    let openStatus: () -> Void
    @State var section = 0
    @State private var peerFingerprintDraft = ""
    @State private var confirmForget = false
    private var busy: Bool { app.setupReadiness.busy }
    private var sessionActive: Bool { app.controlling || app.switchingMode || app.videoPhase == "active" }

    var body: some View {
        VStack(alignment: .leading, spacing: 14) {
            DiagnosticTabs(section: $section)
            switch section {
            case 1:
                DashboardCard {
                    SectionHeading(WorkspaceUI.network, icon: "cable.connector")
                    Text(app.linkMessage).font(.callout)
                    Button(WorkspaceUI.refreshNetwork) {
                        app.refreshNetwork()
                        app.refreshHardware()
                    }
                    HardwarePanel(app: app)
                }
            case 2:
                diagnosticsCard
                connectionCard
                manualTrustCard
            default:
                DiagnosticOverview(app: app)
                HStack {
                    Button("連線詳情", action: openStatus).buttonStyle(.borderedProminent).tint(WorkspacePalette.accent)
                    Button(WorkspaceUI.inspectDebug) { section = 2 }
                }
            }
        }
        .onAppear { peerFingerprintDraft = app.expectedFingerprint }
        .confirmationDialog("忘記已配對裝置？之後需要重新配對才能連線。", isPresented: $confirmForget) {
            Button("忘記此裝置", role: .destructive) { app.revokePeer() }
            Button("取消", role: .cancel) {}
        }
    }

    private var connectionCard: some View {
        DashboardCard {
            Text("連線與配對").font(.headline)
            LabeledContent("對方連線位址") {
                TextField("例如 192.168.1.20:53001", text: $app.remoteAddress)
                    .disabled(app.connectionState == "connected" || busy || app.controlling)
                    .onSubmit { app.saveConnectionSettings() }
            }
            Hint("平常由「尋找裝置」自動填入。連線中無法修改。")
            Toggle("下次只連線共用剪貼簿", isOn: $app.clipboardOnly)
                .disabled(
                    !["disconnected", "error"].contains(app.connectionState) || app.recoveryActive || app.checkingLink
                )
                .onChange(of: app.clipboardOnly) { _ in app.saveConnectionSettings() }
            Hint("開啟後，連線不提供鍵鼠控制與延伸桌面，只同步剪貼簿。請先中斷連線再切換。")
            HStack {
                Button(WorkspaceUI.pairAnother, action: pairAnother)
                    .disabled(sessionActive || ["connecting", "waiting_approval"].contains(app.pairingPhase))
                Button("忘記此裝置", role: .destructive) { confirmForget = true }
                    .disabled(app.expectedFingerprint.isEmpty || sessionActive)
                Spacer()
                Button("連線詳情", action: openStatus)
            }
        }
    }

    private var diagnosticsCard: some View {
        DashboardCard {
            HStack {
                SectionHeading(WorkspaceUI.reportTitle, icon: "stethoscope")
                Spacer()
                Button(WorkspaceUI.refresh) {
                    app.refreshPermissions()
                    app.refreshNetwork()
                    app.refreshHardware()
                }
            }
            Text(app.connectionMessage).textSelection(.enabled)
            Text(app.videoMessage).textSelection(.enabled)
            DiagnosticCopyView(app: app, alwaysVisible: true)
        }
    }

    private var manualTrustCard: some View {
        DashboardCard {
            DisclosureGroup("手動憑證配對（備援）") {
                Hint("一般使用只需要配對碼。建立身分或信任操作會中斷目前的連線。")
                Button("建立／讀取本機身分") { app.createIdentity() }.disabled(app.controlling || app.switchingMode)
                if !app.ownFingerprint.isEmpty {
                    Text("本機指紋：\(app.ownFingerprint)").font(.system(.caption, design: .monospaced))
                        .textSelection(.enabled)
                    Button("顯示公開憑證") {
                        NSWorkspace.shared.activateFileViewerSelecting([URL(fileURLWithPath: app.ownCertificatePath)])
                    }
                }
                HStack {
                    TextField("對方公開憑證路徑", text: $app.peerCertificate)
                    Button(WorkspaceUI.chooseFile) {
                        let panel = NSOpenPanel()
                        panel.canChooseDirectories = false
                        panel.allowsMultipleSelection = false
                        if panel.runModal() == .OK, let url = panel.url { app.peerCertificate = url.path }
                    }
                }
                TextField("已核對的裝置指紋", text: $peerFingerprintDraft)
                    .font(.system(.caption, design: .monospaced))
                Button("核對後信任此裝置") {
                    app.trustPeer(certificate: app.peerCertificate, fingerprint: peerFingerprintDraft)
                }
                .disabled(
                    app.controlling || app.switchingMode || app.peerCertificate.isEmpty
                        || peerFingerprintDraft.isEmpty)
            }
        }
    }
}
