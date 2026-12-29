import SwiftUI
import UniformTypeIdentifiers

/// Files waiting on this Mac and transfer progress, from `ss_files_json` (0.15).
struct FileQueue: Decodable, Equatable {
    struct Item: Decodable, Equatable, Identifiable {
        let id: UInt64
        let name: String
        let size: UInt64
    }
    struct Progress: Decodable, Equatable {
        var sent: UInt32 = 0
        var send_total: UInt32 = 0
        var received: UInt32 = 0
        var receive_total: UInt32 = 0
    }
    var files: [Item] = []
    var progress = Progress()
    var limit: UInt64 = 16 << 20
    var notice: String?

    /// "傳送中 40%" or "接收中 12%" while a file moves.
    var progressLabel: String? {
        func part(_ done: UInt32, _ total: UInt32) -> UInt64? {
            total != 0 && done < total ? UInt64(done) * 100 / UInt64(total) : nil
        }
        if let p = part(progress.received, progress.receive_total) { return "接收中 \(p)%" }
        if let p = part(progress.sent, progress.send_total) { return "傳送中 \(p)%" }
        return nil
    }
    var sending: Bool { progress.send_total != 0 && progress.sent < progress.send_total }
    static func size(_ bytes: UInt64) -> String {
        ByteCountFormatter.string(fromByteCount: Int64(bytes), countStyle: .file)
    }
}
/// A file waiting for the person to confirm sending it.
struct PendingSend: Equatable {
    let url: URL
    let peer: String?
}

struct FileTransferView: View {
    @ObservedObject var app: AppState
    @State private var pending: PendingSend?
    @State private var targeted = false
    private var ready: Bool {
        app.clipboardSync && app.clipboardSupported && app.connectionState == .connected
    }
    var body: some View {
        VStack(alignment: .leading, spacing: 10) {
            Text("檔案與圖片").font(.headline)
            VStack(alignment: .leading, spacing: 10) {
                Hint("拖入或選取一個檔案傳給對方。")
                    .help(
                        "單檔最多 \(app.fileQueue.limit >> 20) MiB；收到的檔案依序列出，另存或略過。"
                            + (app.imageAgreement ? "PNG 圖片隨剪貼簿同步，最多 4 MiB。" : ""))
                if let pending {
                    HStack {
                        Text("傳送「\(pending.url.lastPathComponent)」？").lineLimit(1).truncationMode(.middle)
                        Spacer()
                        Button("取消") { self.pending = nil }.keyboardShortcut(.cancelAction)
                        Button("傳送") { send(pending) }.buttonStyle(.borderedProminent).keyboardShortcut(.defaultAction)
                    }
                }
                Button("選取檔案…") {
                    let panel = NSOpenPanel()
                    panel.canChooseDirectories = false
                    panel.allowsMultipleSelection = false
                    if panel.runModal() == .OK, let url = panel.url { confirm(url) }
                }.disabled(!ready)
                if let progress = app.fileQueue.progressLabel {
                    Text(progress).font(.callout).monospacedDigit()
                }
                ForEach(app.fileQueue.files) { item in
                    HStack {
                        Text(item.name + "，" + FileQueue.size(item.size)).lineLimit(1).truncationMode(.middle)
                        Spacer()
                        Button("另存…") { save(item) }
                        Button("略過") {
                            app.transferNotice = app.session.takeFile(item.id, to: nil) ?? ""
                            app.refreshFiles()
                        }
                    }
                }
                if !app.transferNotice.isEmpty { Text(app.transferNotice).font(.caption) }
            }.frame(maxWidth: .infinity, alignment: .leading).padding(8)
                .background(
                    RoundedRectangle(cornerRadius: WorkspaceUI.radiusControl)
                        .strokeBorder(
                            targeted ? Color.accentColor : .clear, style: StrokeStyle(lineWidth: 2, dash: [5]))
                )
                .dropDestination(for: URL.self) { items, _ in
                    guard ready, items.count == 1, let url = items.first, url.isFileURL else { return false }
                    confirm(url)
                    return true
                } isTargeted: {
                    targeted = $0
                }
        }
    }
    private func save(_ item: FileQueue.Item) {
        let panel = NSSavePanel()
        panel.nameFieldStringValue = item.name
        guard panel.runModal() == .OK, let url = panel.url else { return }
        if FileManager.default.fileExists(atPath: url.path) {
            app.transferNotice = "請使用新檔名，不會覆寫既有檔案"
            return
        }
        app.transferNotice = app.session.takeFile(item.id, to: url) ?? "已儲存"
        app.refreshFiles()
    }
    /// Asks inline, without a modal alert: "傳送" is on the right and Return does not cancel.
    private func confirm(_ url: URL) {
        pending = PendingSend(url: url, peer: app.routeFingerprint)
    }
    private func send(_ item: PendingSend) {
        pending = nil
        guard let peer = item.peer, peer == app.routeFingerprint else {
            app.transferNotice = "連線裝置已變更，請重新確認"
            return
        }
        guard ready else {
            app.transferNotice = "請先連線並啟用共用剪貼簿"
            return
        }
        app.transferNotice = app.session.sendFile(item.url) ?? "已排入傳送"
    }
}
