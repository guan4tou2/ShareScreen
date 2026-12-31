import AppKit
import SwiftUI

/// Things a person changes now and then: names, typing, speed, permissions, updates.
struct SettingsTab: View {
    @ObservedObject var app: AppState
    @State private var loginItem = LoginItem.State.unavailable
    @State private var loginItemError: String?
    /// Open by default with 連線與啟動 and 共用剪貼簿與檔案, the cards people change most.
    @State private var showInput = true
    @State private var showDisplay = false
    @State private var showPermissions = false
    @State private var showInstallation = false
    /// Daily switches stay open; infrequent tuning folds behind summary rows (progressive disclosure).
    var body: some View {
        VStack(alignment: .leading, spacing: WorkspaceUI.sectionGap) {
            generalCard
            filesCard
            permissionsCard
            inputCard
            displayCard
            installationCard
        }
        .toggleStyle(.switch)
        .onAppear {
            showPermissions = !app.accessibilityGranted || !app.screenCaptureGranted
        }
        .onChange(of: app.accessibilityGranted) { granted in
            if !granted { showPermissions = true }
        }
        .onChange(of: app.screenCaptureGranted) { granted in
            if !granted { showPermissions = true }
        }
    }

    private var filesCard: some View {
        DashboardCard {
            SectionHeading(WorkspaceUI.filesTitle, icon: WorkspaceUI.iconFiles)
            Toggle("與對方共用剪貼簿", isOn: $app.clipboardSync)
                .onChange(of: app.clipboardSync) { _ in app.updateClipboardSync() }
            Hint(
                app.connectionState == .connected && !app.clipboardSupported
                    ? "目前的接收端版本不支援共用剪貼簿，請更新對方的 ShareScreen。"
                    : "連線期間同步文字與 PNG 圖片；複製檔案後在另一台按 ⌘V 或 Ctrl+V 時才傳送。"
            )
            .help("純文字上限 256 KiB、PNG 圖片 4 MiB；密碼管理工具標記為機密的內容不會傳送。檔案一次最多 32 個、單檔 256 MiB。")
        }
    }

    private var displaySummary: String {
        QualityPreset.matching(app.streamProfile)?.title ?? app.streamProfile.choiceLabel
    }

    private var displayCard: some View {
        SettingsExpanderCard(
            WorkspaceUI.displayTitle, icon: WorkspaceUI.iconDisplay, summary: displaySummary,
            expanded: $showDisplay
        ) {
            if app.videoPhase == .active {
                Hint("延伸桌面使用中變更時，會先停止再以新設定重新開始。")
            }
            QualitySettings(app: app)
            if app.peerPlatform == "macos" {
                Hint("對方是 Mac：延伸桌面固定使用 1080p、H.264 低延遲；更新率依上方設定，最高 60 fps。")
            }
            Divider()
            Text("跨螢幕視窗").font(.headline)
            if NSScreen.screensHaveSeparateSpaces {
                Hint("目前各螢幕使用獨立桌面。如需同一視窗跨兩個 Mac 畫面，請到「系統設定」的「桌面與 Dock」，在「指揮中心」關閉「顯示器具有獨立的 Spaces」，再登出並重新登入。")
            } else {
                Hint("螢幕共用桌面。一般視窗可跨越兩個相鄰的 Mac 畫面。")
            }
        }
    }

    private var generalCard: some View {
        DashboardCard {
            SectionHeading(WorkspaceUI.generalTitle, icon: WorkspaceUI.iconGeneral)
            Toggle(
                WorkspaceUI.allowPeerModes,
                isOn: Binding(get: { app.rememberWorkspaceAccess }, set: { app.setRememberedWorkspaceAccess($0) })
            )
            .disabled(app.expectedFingerprint.isEmpty)
            Hint("只套用到目前的裝置").help("只套用到目前選擇的已配對裝置。開始控制時自動允許；停止控制或斷線時暫停，下次開始控制再恢復。")
            Divider()
            Picker(
                "連入控制",
                selection: Binding(
                    get: { app.standbyMode },
                    set: {
                        app.standbyMode = $0
                        app.saveConnectionSettings()
                        app.restartStandby()
                    })
            ) {
                Text("每次詢問").tag(StandbyMode.ask)
                Text("已配對直接允許").tag(StandbyMode.auto)
                Text("關閉").tag(StandbyMode.off)
            }
            Toggle(
                "連入時也接收畫面",
                isOn: Binding(
                    get: { app.standbyVideo },
                    set: {
                        app.standbyVideo = $0
                        app.saveConnectionSettings()
                        app.restartStandby()
                    })
            ).disabled(app.standbyMode == .off)
            Hint("未配對的電腦一律拒絕").help("沒有控制其他電腦時，已配對的電腦可以連入控制這台 Mac。未配對的電腦一律拒絕。")
            Toggle(
                WorkspaceUI.statusHints,
                isOn: Binding(
                    get: { app.statusHints },
                    set: {
                        app.statusHints = $0
                        app.saveConnectionSettings()
                    })
            )
            Hint(WorkspaceUI.statusHintsHint).help("鎖定游標、暫停、停止與延伸桌面開關時，在螢幕上方短暫顯示；游標回到 Mac 時標出落點。")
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
            Picker(
                "斷線後",
                selection: Binding(
                    get: {
                        ReconnectPolicy(
                            automatic: app.automaticConnection, resume: app.resumeControlAutomatically)
                    },
                    set: { policy in
                        let wasAutomatic = app.automaticConnection
                        app.automaticConnection = policy != .manual
                        app.resumeControlAutomatically = policy == .resume
                        app.saveConnectionSettings()
                        if app.automaticConnection && !wasAutomatic { app.findWindows() }
                        if !app.automaticConnection { app.cancelAutomaticRouting() }
                    })
            ) {
                ForEach(ReconnectPolicy.allCases) { Text($0.title).tag($0) }
            }
            .help("恢復只在同一台已配對裝置、螢幕排列沒變且 Mac 已解鎖時發生。按中斷連線不會恢復。")
            Toggle(
                WorkspaceUI.loginLaunch,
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

    private var inputSummary: String {
        app.windowsModifiers.rawValue + (app.sharedPeerInput ? "，共用游標" : "")
    }

    private var inputCard: some View {
        SettingsExpanderCard(
            WorkspaceUI.inputTitle, icon: WorkspaceUI.iconInput, summary: inputSummary, expanded: $showInput
        ) {
            Picker("Caps Lock／Fn 切換 Windows 中英文", selection: $app.inputMethodShortcut) {
                ForEach(InputMethodShortcut.allCases) { Text($0.title).tag($0) }
            }.disabled(app.controlling).onChange(of: app.inputMethodShortcut) { _ in app.saveConnectionSettings() }
            Hint("微軟注音使用 Shift").help("微軟注音使用 Shift。Fn 組合鍵與 Mac 本機輸入法維持原功能。")
            Divider()
            SpeedControls(app: app)
            Toggle(WorkspaceUI.reverseScroll, isOn: $app.invertScroll).onChange(of: app.invertScroll) { _ in
                app.updateInputTuning()
            }
            Toggle(WorkspaceUI.acceleration, isOn: $app.acceleration).onChange(of: app.acceleration) { _ in
                app.updateInputTuning()
            }
            Picker(
                "Windows 修飾鍵", selection: Binding(get: { app.windowsModifiers }, set: { app.changeModifiers($0) })
            ) {
                ForEach(WindowsModifierMode.allCases, id: \.self) { mode in Text(mode.rawValue).tag(mode) }
            }
            if app.windowsModifiers == .shared {
                Hint("⌘C 與 Ctrl+C 都能複製").help("在 Windows 可用 ⌘C 或 Ctrl+C 複製，左 Option 是 Alt。回到 Mac 後維持原本快捷鍵。")
            }
            Toggle("Windows 的滑鼠和鍵盤也能操作這個游標", isOn: $app.sharedPeerInput)
                .onChange(of: app.sharedPeerInput) { _ in app.saveConnectionSettings() }
            Hint("動哪一台的滑鼠就由哪一台接手").help(
                "鍵鼠控制期間，兩台電腦共用一個游標：動哪一台的滑鼠或觸控板，就由哪一台接手，可移到任一螢幕。Windows 鍵盤在游標位於 Mac 時輸入到 Mac。需要兩台都更新到支援的版本。")
            Divider()
            Toggle("游標在螢幕角落時不跨到對方", isOn: $app.edgeCrossing.corners)
            Toggle("Mac 上有全螢幕 App 時不跨到對方", isOn: $app.edgeCrossing.fullScreen)
            Picker("跨到對方時需按住", selection: $app.edgeCrossing.modifier) {
                ForEach(EdgeCrossingGuard.Modifier.allCases) { Text($0.title).tag($0) }
            }
            Hint("在邊緣連推兩次也能跨過去").help("被擋下時，在邊緣連推兩次（半秒內）一樣會跨過去。控制期間按 Ctrl＋Option＋L 可把游標鎖在目前那台，再按一次解除。")
        }
        .onChange(of: app.edgeCrossing) { _ in app.updateInputTuning() }
    }

    private var allPermissionsGranted: Bool {
        app.accessibilityGranted && app.screenCaptureGranted
    }

    private var permissionsCard: some View {
        SettingsExpanderCard("Mac 權限", icon: "checkmark.shield", expanded: $showPermissions) {
            StatusPill(
                text: allPermissionsGranted ? "已全部授權" : "尚有項目待授權",
                tone: allPermissionsGranted ? .ok : .warn
            )
        } content: {
            HStack {
                Hint("控制與延伸桌面所需的系統授權狀態。")
                Spacer()
                Button("重新檢查") { app.refreshPermissions() }
            }
            permissionRow("鍵鼠控制", detail: "用本機的鍵盤與觸控板操作對方電腦", granted: app.accessibilityGranted, capture: false)
            Divider()
            permissionRow(
                "螢幕錄製", detail: "只用於\(WorkspaceUI.macMode)：擷取新建的延伸畫面並傳到所選螢幕", granted: app.screenCaptureGranted,
                capture: true)
            if !allPermissionsGranted {
                DisclosureGroup("設定頁找不到 ShareScreen，或開關已開卻仍未授權？") {
                    Hint("在權限頁加入 ShareScreen").help("在對應的權限頁按「加入」，選擇目前的 ShareScreen 並開啟。若舊項目已開啟卻仍被拒絕，先移除舊項目再重新加入。")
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
                .foregroundStyle(granted ? WorkspacePalette.ok : WorkspacePalette.warn).frame(width: 18)
            VStack(alignment: .leading, spacing: 3) {
                Text(name + (granted ? "，已授權" : "，待授權"))
                Hint(detail)
            }
            Spacer()
            Button(granted ? "查看設定" : "開啟設定") { app.openPermissionSettings(screenCapture: capture) }
        }
    }

    private var installationVersion: String {
        [
            Bundle.main.object(forInfoDictionaryKey: "CFBundleShortVersionString") as? String ?? "開發版",
            BuildLabel.text(BuildLabel.current),
        ].compactMap { $0 }.joined(separator: "，")
    }

    private var installationCard: some View {
        SettingsExpanderCard(
            "安裝與版本", icon: WorkspaceUI.iconAbout, summary: installationVersion, expanded: $showInstallation
        ) {
            Label(
                InstallationContext.fixedLocation ? "已安裝在固定位置" : "目前從開發／暫存位置執行",
                systemImage: InstallationContext.fixedLocation ? "checkmark.circle" : "folder.badge.questionmark")
            if !InstallationContext.fixedLocation {
                Hint("更新會保留配對與排列").help("建議把 ShareScreen 放進「應用程式」。更新會保留配對與排列。")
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
                Hint("缺少功能時才需要更新").help("只在 Windows 缺少所需功能時更新。更新前先從 Windows 通知區結束舊程式；配對與排列會保留。")
            }
        }
    }
}

/// Rarely needed tools: addresses, connection path and pairing management.
struct AdvancedTab: View {
    @ObservedObject var app: AppState
    let pairAnother: () -> Void
    let openStatus: () -> Void
    @State var section = 0
    @State private var confirmForget = false
    private var busy: Bool { app.setupReadiness.busy }
    private var sessionActive: Bool { app.controlling || app.switchingMode || app.videoPhase == .active }

    var body: some View {
        VStack(alignment: .leading, spacing: 14) {
            DiagnosticTabs(section: $section)
            switch section {
            case 1:
                DashboardCard {
                    SectionHeading(WorkspaceUI.network, icon: WorkspaceUI.iconNetwork)
                    Text(app.linkMessage).font(.callout)
                    Button(WorkspaceUI.refreshNetwork) { app.refreshNetwork() }
                    LinkPanel(app: app)
                }
            case 2:
                diagnosticsCard
                connectionCard
            default:
                DiagnosticOverview(app: app)
                HStack {
                    Button("連線詳情", action: openStatus).buttonStyle(WorkspaceButtonStyle(.primary))
                    Button(WorkspaceUI.inspectDebug) { section = 2 }
                }
            }
        }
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
                    .disabled(app.connectionState == .connected || busy || app.controlling)
                    .onSubmit { app.saveConnectionSettings() }
            }
            Hint("平常由「尋找裝置」自動填入。連線中無法修改。")
            HStack {
                Button(WorkspaceUI.pairAnother, action: pairAnother)
                    .disabled(sessionActive || app.pairingPhase.isBusy)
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
                SectionHeading(WorkspaceUI.reportTitle, icon: WorkspaceUI.iconDiagnostics)
                Spacer()
                Button(WorkspaceUI.refresh) {
                    app.refreshPermissions()
                    app.refreshNetwork()
                }
            }
            DiagnosticKPIRow(app: app)
            Text(app.connectionMessage).textSelection(.enabled)
            Text(app.videoMessage).textSelection(.enabled)
            DiagnosticCopyView(app: app, alwaysVisible: true)
        }
    }
}

/// What happens after the connection drops: one choice instead of two dependent switches.
enum ReconnectPolicy: String, CaseIterable, Identifiable {
    case manual, reconnect, resume
    var id: String { rawValue }
    init(automatic: Bool, resume: Bool) {
        self = !automatic ? .manual : resume ? .resume : .reconnect
    }
    var title: String {
        switch self {
        case .manual: return "手動連線"
        case .reconnect: return "自動重連"
        case .resume: return "自動重連並恢復上次狀態"
        }
    }
}
