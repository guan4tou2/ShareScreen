import SwiftUI
import UniformTypeIdentifiers

struct SharedFile: Equatable {
    static let limit = 16 * 1024 * 1024
    let name: String
    let bytes: Data
    init?(name: String, bytes: Data) {
        guard !name.isEmpty, name.utf8.count <= 1024, bytes.count <= Self.limit else { return nil }
        self.name = name
        self.bytes = bytes
    }
    init?(wire: String) {
        guard wire.utf8.count <= Self.limit * 4 / 3 + 1536 else { return nil }
        let parts = wire.split(separator: ":", maxSplits: 2, omittingEmptySubsequences: false)
        guard parts.count == 3, parts[0] == "ShareScreen-File/1", let raw = Data(base64Encoded: String(parts[1])),
            let name = String(data: raw, encoding: .utf8), let bytes = Data(base64Encoded: String(parts[2]))
        else { return nil }
        self.init(name: name, bytes: bytes)
    }
    var wire: String {
        "ShareScreen-File/1:" + Data(name.utf8).base64EncodedString() + ":" + bytes.base64EncodedString()
    }
    var displayName: String {
        let safe = name.unicodeScalars.filter {
            !CharacterSet.controlCharacters.contains($0) && !CharacterSet(charactersIn: "/:\\").contains($0)
                && $0.properties.generalCategory != .format
        }
        return String(String.UnicodeScalarView(safe).prefix(100))
    }
}
struct FileTransferView: View {
    @ObservedObject var app: AppState
    private var ready: Bool {
        app.clipboardSync && app.clipboardSupported && app.connectionState == "connected"
            && app.peerAppVersion?.hasPrefix("0.14.") == true
    }
    var body: some View {
        VStack(alignment: .leading, spacing: 10) {
            Text("檔案與圖片").font(.headline)
            VStack(alignment: .leading, spacing: 10) {
                Hint("兩端 0.14 開啟共用剪貼簿後，拖入或選取一個檔案（最多 16 MiB）。接收端只保留最新一份，另存後再傳下一份。")
                Toggle("本次連線自動同步 PNG（最多 4 MiB）", isOn: $app.shareImages).disabled(!ready).onChange(of: app.shareImages)
                { enabled in
                    app.clipboard.reset()
                    if ready { app.session.requestImages(enabled) }
                }
                if app.shareImages { Hint(app.imageAgreement ? "兩端已同意，同步新複製的 PNG 圖片。" : "請在 Windows 設定先勾選 PNG，再開始共享。") }
                HStack {
                    Button("選取檔案…") {
                        let panel = NSOpenPanel()
                        panel.canChooseDirectories = false
                        panel.allowsMultipleSelection = false
                        if panel.runModal() == .OK, let url = panel.url { confirm(url) }
                    }
                    Button("傳送剪貼簿 PNG") {
                        let board = NSPasteboard.general
                        guard ClipboardSync.privateTypes.isDisjoint(with: board.types?.map(\.rawValue) ?? []),
                            let data = board.data(forType: .png), let item = SharedFile(name: "Image.png", bytes: data)
                        else {
                            app.transferNotice = "請複製不超過 16 MiB 的一般 PNG 圖片"
                            return
                        }
                        send(item)
                    }
                }.disabled(!ready)
                if let item = app.receivedFile {
                    HStack {
                        Text(item.displayName + "，" + String(item.bytes.count) + " B").lineLimit(1)
                        Spacer()
                        Button("另存…") {
                            let panel = NSSavePanel()
                            panel.nameFieldStringValue = "ShareScreen.bin"
                            if panel.runModal() == .OK, let url = panel.url {
                                do {
                                    try item.bytes.write(to: url, options: .withoutOverwriting)
                                    if app.receivedFile == item {
                                        app.receivedFile = nil
                                        app.transferNotice = "已儲存"
                                    }
                                } catch { app.transferNotice = "未儲存，請使用新檔名或檢查資料夾權限。" }
                            }
                        }
                        Button("捨棄") {
                            app.receivedFile = nil
                            app.transferNotice = ""
                        }
                    }
                }
                if !app.transferNotice.isEmpty { Text(app.transferNotice).font(.caption) }
            }.frame(maxWidth: .infinity, alignment: .leading).padding(8).dropDestination(for: URL.self) { items, _ in
                guard ready, items.count == 1, let url = items.first, url.isFileURL else { return false }
                confirm(url)
                return true
            }
        }
    }
    private func confirm(_ url: URL) {
        let peer = app.routeFingerprint
        let alert = NSAlert()
        alert.messageText = "要傳送「" + url.lastPathComponent + "」給目前的裝置嗎？"
        alert.informativeText = "接收方須自行另存，檔案不會寫入剪貼簿。"
        alert.addButton(withTitle: "取消")
        alert.addButton(withTitle: "傳送")
        guard alert.runModal() == .alertSecondButtonReturn else { return }
        guard let peer, peer == app.routeFingerprint else {
            app.transferNotice = "連線裝置已變更，請重新確認"
            return
        }
        do {
            let attrs = try url.resourceValues(forKeys: [.isRegularFileKey, .isSymbolicLinkKey, .fileSizeKey])
            guard attrs.isRegularFile == true, attrs.isSymbolicLink != true,
                (attrs.fileSize ?? Int.max) <= SharedFile.limit
            else {
                app.transferNotice = "只接受不超過 16 MiB 的一般檔案"
                return
            }
            let handle = try FileHandle(forReadingFrom: url)
            defer { try? handle.close() }
            let bytes = try handle.read(upToCount: SharedFile.limit + 1) ?? Data()
            guard bytes.count == attrs.fileSize, let item = SharedFile(name: url.lastPathComponent, bytes: bytes) else {
                app.transferNotice = "檔案已變更或過大"
                return
            }
            send(item)
        } catch { app.transferNotice = "無法讀取，請確認檔案權限。" }
    }
    private func send(_ item: SharedFile) {
        guard ready else {
            app.transferNotice = "請先連線並啟用共用剪貼簿"
            return
        }
        app.transferNotice =
            app.session.sendAttachment(item.wire) ? "已排入傳送，請在 Windows 按「另存檔案」並自行填入副檔名。" : "未排入傳送，請確認連線或上一個檔案是否仍在等候。"
    }
}
