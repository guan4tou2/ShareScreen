import AppKit
import Combine
import SwiftUI

struct ConnectionView: View {
    @ObservedObject var app: AppState
    @Environment(\.openWindow) private var openWindow
    @State private var showPairing = false
    @State private var peerFingerprintDraft = ""
    @State private var confirmForget = false
    @State private var selectedTab = 0
    @State private var showDevices = false
    private let permissionTimer = Timer.publish(every: 2, on: .main, in: .common).autoconnect()
    private var readiness: SetupReadiness { app.setupReadiness }
    private var pairingBusy: Bool { ["connecting", "waiting_approval"].contains(app.pairingPhase) }
    private var switching: Bool { !["off", "error", "active"].contains(app.videoPhase) }
    private var title: String {
        if app.controlling { return app.remoteOwnership ? "正在操作 Windows" : "跨螢幕控制已啟用" }
        if switching { return "正在切換顯示模式" }
        if app.connectionState == "connected" { return app.videoPhase == "active" ? "Mac 延伸桌面已連線" : "Windows 已連線" }
        if app.connectionState == "connecting" { return "正在連線到 Windows" }
        return app.expectedFingerprint.isEmpty ? "準備你的共享工作區" : "工作區尚未連線"
    }
    var body: some View {
        VStack(alignment: .leading, spacing: 14) {
            HStack(spacing: 12) {
                Image(systemName: "display").font(.largeTitle).foregroundStyle(Color.accentColor)
                VStack(alignment: .leading, spacing: 4) {
                    Text("ShareScreen").font(.title2).bold()
                    Text(title).font(.callout).foregroundStyle(.secondary)
                }
                Spacer()
                Button("連線詳情") { openWindow(id: "connection-status") }
            }.padding(.horizontal, 20).padding(.top, 18)
            TabView(selection: $selectedTab) {
                ScrollView {
                    VStack(alignment: .leading, spacing: 14) {
                        nextStep
                        if app.expectedFingerprint.isEmpty || showPairing {
                            pairingCard
                        } else if showDevices {
                            pairedDiscoveryCard
                        }
                        modeCard
                        arrangementCard
                        if !app.accessibilityGranted || !app.screenCaptureGranted {
                            permissionsCard
                        } else {
                            DisclosureGroup("Mac 權限已就緒") { permissionsCard }
                        }
                    }.padding(20)
                }.tabItem { Label("工作區", systemImage: "display") }.tag(0)
                ScrollView {
                    VStack(alignment: .leading, spacing: 14) {
                        installationCard
                        settingsCard
                        DashboardCard { HardwarePanel(app: app) }
                        advancedCard
                    }.padding(20)
                }.tabItem { Label("設定", systemImage: "gearshape") }.tag(1)
            }
            Text("Ctrl＋Option＋Escape 隨時停止遠端控制").font(.caption).foregroundStyle(.secondary)
                .frame(maxWidth: .infinity).padding(.bottom, 12)
        }
        .frame(minWidth: 640, minHeight: 540)
        .onAppear {
            app.refreshPermissions()
            peerFingerprintDraft = app.expectedFingerprint
        }
        .onReceive(permissionTimer) { _ in app.refreshPermissions() }
        .onReceive(NotificationCenter.default.publisher(for: NSApplication.didBecomeActiveNotification)) { _ in
            app.refreshPermissions()
        }
        .onChange(of: app.pairingPhase) { phase in if phase == "complete" { showPairing = false } }
        .confirmationDialog("忘記已配對的 Windows？之後需要重新配對才能連線。", isPresented: $confirmForget) {
            Button("忘記此 Windows", role: .destructive) { app.revokePeer() }
            Button("取消", role: .cancel) {}
        }
    }
    private var nextStep: some View {
        DashboardCard {
            HStack {
                Text("連到哪台電腦").font(.headline)
                Spacer()
                if readiness.busy { ProgressView().controlSize(.small) }
            }
            Label(
                app.peerDisplayName.isEmpty
                    ? (app.expectedFingerprint.isEmpty ? "尚未選擇 Windows" : "已配對的 Windows") : app.peerDisplayName,
                systemImage: "laptopcomputer")
            Text(app.linkOverview.title).font(.caption).foregroundStyle(.secondary)
            Text(readiness.explanation).fixedSize(horizontal: false, vertical: true)
            HStack(spacing: 14) {
                status("配對", ready: !app.expectedFingerprint.isEmpty)
                status("連線", ready: app.connectionState == "connected")
                status("排列", ready: app.arrangementReady)
                status("鍵鼠權限", ready: app.accessibilityGranted)
            }.font(.caption)
            HStack {
                Button(readiness.button) { performNextStep() }.buttonStyle(.borderedProminent).disabled(readiness.busy)
                if app.connectionState != "disconnected" {
                    Button("中斷連線") { app.disconnect() }
                }
                if !app.expectedFingerprint.isEmpty && app.connectionState != "connected" && !readiness.busy {
                    Button("重新尋找 Windows") {
                        showDevices = true
                        app.findWindows()
                    }
                }
                Spacer()
                if app.connectionState == "connected" {
                    Button("排列螢幕") { openArrangement() }.disabled(switching)
                }
            }
            if let issue = app.workspaceIssue {
                Label(issue.title, systemImage: "exclamationmark.triangle").foregroundStyle(.orange)
                Text(issue.detail).font(.callout).fixedSize(horizontal: false, vertical: true)
                if issue.action == "查看配對設定" { Button(issue.action) { selectedTab = 1 } }
            } else {
                Text(app.connectionMessage).font(.caption).foregroundStyle(.secondary).fixedSize(
                    horizontal: false, vertical: true)
            }
            if app.resumeAvailable && app.arrangementReady && !app.controlling {
                Button(app.preferredMode == "mac" ? "繼續 Mac 延伸工作區" : "繼續 Windows 控制") { app.continueWorkspace() }
                    .disabled(!app.accessibilityGranted || (app.preferredMode == "mac" && !app.screenCaptureGranted))
            }
        }
    }
    private func status(_ label: String, ready: Bool) -> some View {
        Label(ready ? "\(label)已就緒" : "\(label)待完成", systemImage: ready ? "checkmark.circle.fill" : "circle")
            .foregroundStyle(ready ? Color.green : Color.secondary)
    }
    private func performNextStep() {
        switch readiness.step {
        case .pair:
            showPairing = true
            app.findWindows()
        case .connect: app.connect()
        case .arrange: openArrangement()
        case .permission: app.openPermissionSettings()
        case .ready: app.startControl()
        case .controlling: app.stopControl()
        case .pairing, .connecting, .switching: break
        }
    }
    private func openArrangement() {
        if !app.controlling && ["off", "error"].contains(app.videoPhase) { app.loadRemoteLayout() }
        openWindow(id: "arrange")
    }
    private var pairingCard: some View {
        DashboardCard {
            Text("首次配對").font(.headline)
            Text("1. Windows 顯示配對碼　2. 在這裡輸入　3. Windows 按允許")
                .font(.callout).fixedSize(horizontal: false, vertical: true)
            HStack {
                Button("尋找 Windows") { app.findWindows() }.disabled(pairingBusy)
                Text(app.discoveryMessage).font(.caption).foregroundStyle(.secondary)
            }
            ForEach(app.discoveredWindows) { device in
                HStack {
                    Label(device.name, systemImage: "laptopcomputer")
                    Spacer()
                    Button("選擇") { app.chooseDiscovered(device) }.disabled(pairingBusy)
                }
            }
            DisclosureGroup("找不到電腦？手動輸入 Windows 位址") {
                TextField("Windows IPv4 位址", text: $app.remoteAddress).disabled(pairingBusy)
                Text("位址顯示在 Windows 的連線詳情；兩台需有可通訊的區網或有線連線。")
                    .font(.caption).foregroundStyle(.secondary)
            }
            HStack {
                TextField("六位配對碼", text: $app.pairingCode)
                    .font(.system(.title2, design: .monospaced)).frame(maxWidth: 190).disabled(pairingBusy)
                    .onChange(of: app.pairingCode) { value in
                        let digits = String(value.filter { $0.isASCII && $0.isNumber }.prefix(6))
                        if digits != value { app.pairingCode = digits }
                    }
                Button("配對此 Windows") { app.beginQuickPair() }
                    .disabled(
                        pairingBusy || app.pairingCode.count != 6 || PairingBridge.endpoints(app.remoteAddress) == nil)
                if pairingBusy {
                    Button("取消配對") { app.cancelQuickPair() }
                } else if !app.expectedFingerprint.isEmpty {
                    Button("返回已配對電腦") { showPairing = false }
                }
            }
            Text(app.pairingMessage).font(.caption).textSelection(.enabled)
        }
    }
    private var pairedDiscoveryCard: some View {
        DashboardCard {
            Text("尋找已配對的 Windows").font(.headline)
            let devices = app.discoveredWindows.filter { $0.fingerprint == app.expectedFingerprint }
            if devices.isEmpty {
                Text("等待已記住的 Windows。請在 Windows 啟動共享；找不到時可到設定更新連線位址。")
                    .font(.callout).fixedSize(horizontal: false, vertical: true)
            }
            ForEach(devices) { device in
                HStack {
                    Label(device.name, systemImage: "laptopcomputer")
                    Spacer()
                    Button("選擇並連線") {
                        app.chooseDiscovered(device)
                        app.connect()
                        showDevices = false
                    }
                }
            }
            HStack {
                Button("再次尋找") { app.findWindows() }
                Button("手動設定連線位址") { selectedTab = 1 }
                Spacer()
                Button("收起") { showDevices = false }
            }
            Text("探索結果只用來尋找位址，連線仍核對已配對的身分。").font(.caption).foregroundStyle(.secondary)
        }
    }
    private var modeCard: some View {
        DashboardCard {
            HStack {
                Text("現在怎麼使用").font(.headline)
                Spacer()
                Text(app.videoPhase == "active" ? "Mac 延伸模式" : switching ? "切換中" : "Windows 模式")
                    .font(.caption).foregroundStyle(.secondary)
            }
            Text(app.videoPhase == "active" ? "接收螢幕顯示 Mac，其餘螢幕繼續使用 Windows。" : "跨螢幕操作 Windows，或將其中一個螢幕用作 Mac 延伸桌面。")
                .font(.callout).fixedSize(horizontal: false, vertical: true)
            if app.connectionState == "connected" {
                Picker(
                    "Mac 延伸桌面的接收螢幕", selection: Binding(get: { app.receiverMonitor }, set: { app.selectReceiver($0) })
                ) {
                    Text("選擇接收螢幕").tag("")
                    ForEach(app.remoteMonitors) { monitor in
                        Text("\(app.monitorName(monitor)) · \(monitor.width)×\(monitor.height)").tag(monitor.id)
                    }
                }.disabled(switching || app.videoPhase == "active")
                if !app.videoSupported {
                    Text("目前 Windows 版本不支援延伸桌面，請更新 Windows ShareScreen。").font(.caption).foregroundStyle(.secondary)
                } else if app.remoteMonitors.isEmpty {
                    Text("尚未取得 Windows 螢幕。請確認連線，再重新載入螢幕資訊。").font(.caption).foregroundStyle(.secondary)
                }
            }
            DisclosureGroup("模式差異與相容限制") {
                Text("Windows 模式：所有 Windows 螢幕顯示 Windows。Mac 延伸模式：所選螢幕顯示 Mac 的獨立桌面，其餘維持 Windows。")
                Text("不限定螢幕品牌或筆電／桌機；合計最多 8 個螢幕。Mac 延伸一次使用一個螢幕，影像為 1080p／30 fps，保持比例置中，必要時留黑邊。")
            }.font(.caption).foregroundStyle(.secondary)
            HStack {
                Button("Windows 模式") { app.chooseWindowsMode() }.disabled(
                    switching || (app.preferredMode == "windows" && ["off", "error"].contains(app.videoPhase)))
                Button("Mac 延伸模式") { app.startMacMode() }
                    .disabled(
                        !app.macModeTargetReady
                            || !app.accessibilityGranted || !app.screenCaptureGranted
                            || !["off", "error"].contains(app.videoPhase))
                if switching { ProgressView().controlSize(.small) }
            }
            Text(WorkspaceIssue.explain(app.videoMessage)?.title ?? app.videoMessage).font(.caption).fixedSize(
                horizontal: false, vertical: true)
            if app.videoPhase == "error", let issue = WorkspaceIssue.explain(app.videoMessage) {
                Text(issue.detail).font(.caption).foregroundStyle(.secondary)
            }
            DisclosureGroup("游標與捲動速度") { SpeedControls(app: app) }
            if !app.screenCaptureGranted {
                Text("Mac 延伸模式還需要下方的畫面擷取權限；鍵鼠共享可以先使用。").font(.caption).foregroundStyle(.secondary)
            }
        }
    }
    private var arrangementCard: some View {
        DashboardCard {
            HStack {
                Text("螢幕怎麼排列").font(.headline)
                Spacer()
                Button("調整排列") { openArrangement() }.disabled(switching)
            }
            ScreenMapPreview(app: app)
            Text(app.demoMode ? "離線預覽；連線後會核對實際螢幕。" : "綠色邊線可雙向跨越；只有相接的共同區段可以通過。")
                .font(.caption).foregroundStyle(.secondary)
            if !app.nearGaps.isEmpty {
                Label("螢幕間有小縫隙，請到調整排列按「貼齊此邊」。", systemImage: "exclamationmark.triangle").font(.caption).foregroundStyle(
                    .orange)
            }
        }
    }
    private var permissionsCard: some View {
        DashboardCard {
            HStack {
                Text("Mac 權限").font(.headline)
                Spacer()
                Button("重新檢查") { app.refreshPermissions() }
            }
            permissionRow("鍵鼠控制", detail: "使用 Mac 鍵盤與觸控板操作 Windows", granted: app.accessibilityGranted, capture: false)
            Divider()
            permissionRow("延伸桌面畫面", detail: "擷取新建的 Mac 延伸畫面並傳到所選螢幕", granted: app.screenCaptureGranted, capture: true)
            if !app.accessibilityGranted || !app.screenCaptureGranted {
                DisclosureGroup("設定頁找不到 ShareScreen，或開關已開卻仍未授權？") {
                    Text("在對應權限頁按「加入」，選擇目前程式並開啟；若舊項目已開卻仍拒絕，移除舊項目後重新加入。回來後會重新檢查。")
                        .font(.caption).fixedSize(horizontal: false, vertical: true)
                    HStack {
                        Button("複製目前程式位置") {
                            NSPasteboard.general.clearContents()
                            NSPasteboard.general.setString(Bundle.main.bundlePath, forType: .string)
                        }
                        Text("選擇檔案時按 ⌘⇧G，貼上位置。").font(.caption).foregroundStyle(.secondary)
                    }
                    Text("開發版簽章隨更新改變，macOS 可能要求重新授權；正式發行需固定簽章。")
                        .font(.caption).foregroundStyle(.secondary)
                }
            }
        }
    }
    private func permissionRow(_ name: String, detail: String, granted: Bool, capture: Bool) -> some View {
        HStack {
            VStack(alignment: .leading, spacing: 3) {
                Label(name + (granted ? " · 已授權" : " · 待授權"), systemImage: granted ? "checkmark.circle.fill" : "lock")
                Text(detail).font(.caption).foregroundStyle(.secondary)
            }
            Spacer()
            Button(granted ? "查看設定" : "開啟設定") { app.openPermissionSettings(screenCapture: capture) }
        }
    }
    private var settingsCard: some View {
        DashboardCard {
            Text("日常設定").font(.headline)
            TextField("這台 Windows 的名稱", text: $app.peerDisplayName)
                .onChange(of: app.peerDisplayName) { value in
                    let name = String(
                        value.filter { !$0.unicodeScalars.contains(where: { $0.value < 32 || $0.value == 127 }) }
                            .prefix(64))
                    if name != value { app.peerDisplayName = name }
                    app.saveConnectionSettings()
                }
            Text("Windows 連線位址").font(.caption).foregroundStyle(.secondary)
            TextField("Windows 連線位址", text: $app.remoteAddress)
                .disabled(app.connectionState == "connected" || readiness.busy || app.controlling)
                .onSubmit { app.saveConnectionSettings() }
            Picker("Caps Lock／Fn 切換 Windows 中英文", selection: $app.inputMethodShortcut) {
                ForEach(InputMethodShortcut.allCases) { Text($0.title).tag($0) }
            }.disabled(app.controlling).onChange(of: app.inputMethodShortcut) { _ in app.saveConnectionSettings() }
            Text("微軟注音使用 Shift。Fn 組合鍵與 Mac 本機輸入法維持原功能。")
                .font(.caption).foregroundStyle(.secondary)
            SpeedControls(app: app)
            Toggle("自動尋找已配對連線（有線優先）", isOn: $app.automaticConnection)
                .onChange(of: app.automaticConnection) { enabled in
                    if enabled {
                        app.saveConnectionSettings()
                        app.findWindows()
                    } else {
                        app.cancelAutomaticRouting()
                    }
                }
            Text("啟用後會在睡眠喚醒、暫時斷線時尋找同一台 Windows。恢復後仍需按開始／繼續控制。").font(.caption).foregroundStyle(.secondary)
            HStack {
                Button("配對其他 Windows") {
                    showPairing = true
                    selectedTab = 0
                    app.findWindows()
                }
                .disabled(app.controlling || switching || app.videoPhase == "active" || pairingBusy)
                Button("忘記此 Windows", role: .destructive) { confirmForget = true }
                    .disabled(
                        app.expectedFingerprint.isEmpty || app.controlling || switching || app.videoPhase == "active")
            }
        }
    }
    private var installationCard: some View {
        DashboardCard {
            HStack {
                Text("安裝與版本").font(.headline)
                Spacer()
                Text(Bundle.main.object(forInfoDictionaryKey: "CFBundleShortVersionString") as? String ?? "開發版")
                    .font(.caption).foregroundStyle(.secondary)
            }
            Label(
                InstallationContext.fixedLocation ? "目前已在固定安裝位置" : "目前從開發／暫存位置執行",
                systemImage: InstallationContext.fixedLocation ? "checkmark.circle" : "folder.badge.questionmark")
            Text("Mac 建議固定放在「應用程式」。從磁碟映像拖入即可安裝，更新會保留配對與排列。")
                .font(.callout).fixedSize(horizontal: false, vertical: true)
            HStack {
                Button("顯示目前 App") { InstallationContext.showCurrent() }
                Button("開啟應用程式資料夾") { InstallationContext.showApplications() }
                Button("檢查更新後權限") {
                    app.refreshPermissions()
                    selectedTab = 0
                }
            }
            Text(app.peerVersionMessage).font(.callout)
            if let installer = Bundle.main.url(
                forResource: "ShareScreenSetup-Windows-x64", withExtension: "exe", subdirectory: "Windows")
            {
                HStack {
                    Button("顯示 Windows 安裝檔") { NSWorkspace.shared.activateFileViewerSelecting([installer]) }
                    Button("另存安裝檔到 USB／資料夾…") { InstallationContext.exportWindowsInstaller(installer) }
                }
                Text("只在 Windows 缺少所需功能時更新。將此安裝檔複製到 USB 隨身碟，在 Windows 雙擊安裝；更新前先從通知區離開舊程式，配對與排列保留。").font(.caption)
                    .foregroundStyle(.secondary)
            }
            Text("開發版更新可能需要 macOS 重新認可權限；「工作區」分頁會顯示實際結果。").font(.caption).foregroundStyle(.secondary)
            DiagnosticCopyView(app: app)
        }
    }
    private var advancedCard: some View {
        DashboardCard {
            DisclosureGroup("進階：手動憑證與診斷") {
                Text("一般使用只需一次性配對碼。以下供手動備援，建立身分或信任操作會中斷現有連線。")
                    .font(.caption).foregroundStyle(.secondary)
                Button("建立／讀取本機身分") { app.createIdentity() }.disabled(app.controlling || switching)
                if !app.ownFingerprint.isEmpty {
                    Text("本機指紋：\(app.ownFingerprint)").font(.system(.caption, design: .monospaced)).textSelection(
                        .enabled)
                    Button("顯示公開憑證") {
                        NSWorkspace.shared.activateFileViewerSelecting([URL(fileURLWithPath: app.ownCertificatePath)])
                    }
                }
                HStack {
                    TextField("Windows 公開憑證路徑", text: $app.peerCertificate)
                    Button("選擇檔案") {
                        let panel = NSOpenPanel()
                        panel.canChooseDirectories = false
                        panel.allowsMultipleSelection = false
                        if panel.runModal() == .OK, let url = panel.url { app.peerCertificate = url.path }
                    }
                }
                TextField("已核對的 Windows 指紋", text: $peerFingerprintDraft).font(.system(.caption, design: .monospaced))
                Button("核對後信任此 Windows") {
                    app.trustPeer(certificate: app.peerCertificate, fingerprint: peerFingerprintDraft)
                }
                .disabled(app.controlling || switching || app.peerCertificate.isEmpty || peerFingerprintDraft.isEmpty)
                Button("查看連線與連接埠") { openWindow(id: "connection-status") }
            }
        }
    }
}

private struct DashboardCard<Content: View>: View {
    @ViewBuilder var content: Content
    var body: some View {
        VStack(alignment: .leading, spacing: 12) { content }
            .frame(maxWidth: .infinity, alignment: .leading).padding(16)
            .background(RoundedRectangle(cornerRadius: 12).fill(Color(nsColor: .controlBackgroundColor)))
            .overlay(RoundedRectangle(cornerRadius: 12).stroke(Color.secondary.opacity(0.15)))
    }
}
