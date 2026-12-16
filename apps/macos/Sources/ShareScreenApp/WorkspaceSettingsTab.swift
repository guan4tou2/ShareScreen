import AppKit
import SwiftUI

/// Things a person changes now and then: names, typing, speed, permissions, updates.
struct SettingsTab: View {
    @ObservedObject var app: AppState
    var body: some View {
        VStack(alignment: .leading, spacing: 14) {
            dailyCard
            FileTransferView(app: app)
            QualitySettings(app: app)
            permissionsCard
            installationCard
        }
    }

    private var dailyCard: some View {
        DashboardCard {
            Text("日常設定").font(.headline)
            Picker("連線用途", selection: $app.clipboardOnly) {
                Text("自動協商").tag(false)
                Text("僅剪貼簿").tag(true)
            }
            .pickerStyle(.segmented)
            .disabled(
                !["disconnected", "error"].contains(app.connectionState) || app.recoveryActive || app.checkingLink
            )
            .onChange(of: app.clipboardOnly) { _ in app.saveConnectionSettings() }
            Hint("自動協商會選擇雙方支援的功能。僅剪貼簿要求兩端 0.10.0 以上，仍可單獨暫停同步。請先中斷連線再切換用途。")
            LabeledContent("Windows 名稱") {
                TextField("這台 Windows 的名稱", text: $app.peerDisplayName)
                    .onChange(of: app.peerDisplayName) { value in
                        let name = String(
                            value.filter { !$0.unicodeScalars.contains(where: { $0.value < 32 || $0.value == 127 }) }
                                .prefix(64))
                        if name != value { app.peerDisplayName = name }
                        app.saveConnectionSettings()
                    }
            }
            Picker("Caps Lock／Fn 切換 Windows 中英文", selection: $app.inputMethodShortcut) {
                ForEach(InputMethodShortcut.allCases) { Text($0.title).tag($0) }
            }.disabled(app.controlling).onChange(of: app.inputMethodShortcut) { _ in app.saveConnectionSettings() }
            Hint("微軟注音使用 Shift。Fn 組合鍵與 Mac 本機輸入法維持原功能。")
            Divider()
            SpeedControls(app: app)
            Toggle("反轉 Windows 捲動方向", isOn: $app.invertScroll).onChange(of: app.invertScroll) { _ in
                app.updateInputTuning()
            }
            Toggle("快速移動時加速游標", isOn: $app.acceleration).onChange(of: app.acceleration) { _ in app.updateInputTuning() }
            Toggle("交換 Command 與 Control（Windows）", isOn: $app.swapCommand).disabled(app.controlling).onChange(
                of: app.swapCommand
            ) { _ in app.updateInputTuning() }
            Divider()
            Toggle("自動尋找已配對的 Windows（有線優先）", isOn: $app.automaticConnection)
                .onChange(of: app.automaticConnection) { enabled in
                    if enabled {
                        app.saveConnectionSettings()
                        app.findWindows()
                    } else {
                        app.cancelAutomaticRouting()
                    }
                }
            Hint("睡眠喚醒或暫時斷線後，自動尋找同一台 Windows。恢復連線後仍需要你按開始控制。")
            Divider()
            Toggle("與 Windows 共用剪貼簿（純文字）", isOn: $app.clipboardSync)
                .onChange(of: app.clipboardSync) { _ in app.updateClipboardSync() }
            Hint(
                app.connectionState == "connected" && !app.clipboardSupported
                    ? "目前的 Windows 版本不支援共用剪貼簿，請更新 Windows 上的 ShareScreen。"
                    : "連線期間，在一台電腦複製的文字可以在另一台貼上。自動同步純文字，上限 256 KiB；另可傳檔與選擇同步 PNG；密碼管理工具標記為機密的內容不會傳送。"
            )
        }
    }

    private var permissionsCard: some View {
        DashboardCard {
            HStack {
                Text("Mac 權限").font(.headline)
                Spacer()
                Button("重新檢查") { app.refreshPermissions() }
            }
            permissionRow("鍵鼠控制", detail: "用 Mac 的鍵盤與觸控板操作 Windows", granted: app.accessibilityGranted, capture: false)
            Divider()
            permissionRow(
                "螢幕錄製", detail: "只用於 Mac 延伸模式：擷取新建的延伸畫面並傳到所選螢幕", granted: app.screenCaptureGranted, capture: true)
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
                Text(name + (granted ? " · 已授權" : " · 待授權"))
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
                Text(Bundle.main.object(forInfoDictionaryKey: "CFBundleShortVersionString") as? String ?? "開發版")
                    .font(.caption).foregroundStyle(.secondary)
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
    @State private var peerFingerprintDraft = ""
    @State private var confirmForget = false
    private var busy: Bool { app.setupReadiness.busy }
    private var sessionActive: Bool { app.controlling || app.switchingMode || app.videoPhase == "active" }

    var body: some View {
        VStack(alignment: .leading, spacing: 14) {
            connectionCard
            DashboardCard { HardwarePanel(app: app) }
            diagnosticsCard
            manualTrustCard
        }
        .onAppear { peerFingerprintDraft = app.expectedFingerprint }
        .confirmationDialog("忘記已配對的 Windows？之後需要重新配對才能連線。", isPresented: $confirmForget) {
            Button("忘記此 Windows", role: .destructive) { app.revokePeer() }
            Button("取消", role: .cancel) {}
        }
    }

    private var connectionCard: some View {
        DashboardCard {
            Text("連線與配對").font(.headline)
            LabeledContent("Windows 連線位址") {
                TextField("例如 192.168.1.20:53001", text: $app.remoteAddress)
                    .disabled(app.connectionState == "connected" || busy || app.controlling)
                    .onSubmit { app.saveConnectionSettings() }
            }
            Hint("平常由「尋找 Windows」自動填入。連線中無法修改。")
            HStack {
                Button("配對其他 Windows", action: pairAnother)
                    .disabled(sessionActive || ["connecting", "waiting_approval"].contains(app.pairingPhase))
                Button("忘記此 Windows", role: .destructive) { confirmForget = true }
                    .disabled(app.expectedFingerprint.isEmpty || sessionActive)
                Spacer()
                Button("連線詳情", action: openStatus)
            }
        }
    }

    private var diagnosticsCard: some View {
        DashboardCard {
            Text("診斷").font(.headline)
            DiagnosticCopyView(app: app)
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
                    TextField("Windows 公開憑證路徑", text: $app.peerCertificate)
                    Button("選擇檔案") {
                        let panel = NSOpenPanel()
                        panel.canChooseDirectories = false
                        panel.allowsMultipleSelection = false
                        if panel.runModal() == .OK, let url = panel.url { app.peerCertificate = url.path }
                    }
                }
                TextField("已核對的 Windows 指紋", text: $peerFingerprintDraft)
                    .font(.system(.caption, design: .monospaced))
                Button("核對後信任此 Windows") {
                    app.trustPeer(certificate: app.peerCertificate, fingerprint: peerFingerprintDraft)
                }
                .disabled(
                    app.controlling || app.switchingMode || app.peerCertificate.isEmpty
                        || peerFingerprintDraft.isEmpty)
            }
        }
    }
}
