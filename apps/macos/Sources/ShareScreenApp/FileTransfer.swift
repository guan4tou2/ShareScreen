import SwiftUI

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
/// Copy and paste of files: what moves, and the files an older peer sent with its send button.
struct FileTransferView: View {
    @ObservedObject var app: AppState
    private var remoteSummary: String? {
        guard let files = app.paste.remote, let first = files.first else { return nil }
        let size = FileQueue.size(files.reduce(0) { $0 + $1.size })
        return files.count == 1
            ? "Windows 已複製「\(first.name)」，\(size)" : "Windows 已複製 \(files.count) 個檔案，共 \(size)"
    }
    var body: some View {
        VStack(alignment: .leading, spacing: 10) {
            Text("檔案").font(.headline)
            if app.paste.available {
                Hint("在一台電腦複製檔案，到另一台貼上：游標在 Mac 時按 ⌘V，在 Windows 時按 Ctrl+V。貼上時才傳送。")
                    .help("鍵鼠控制期間有效。單檔最多 \(app.fileQueue.limit >> 20) MiB，一次最多 32 個檔案，不含資料夾。")
                if let remoteSummary {
                    Text(remoteSummary).font(.callout).lineLimit(1).truncationMode(.middle)
                }
            } else {
                Hint("對方的 ShareScreen 版本較舊，無法複製貼上檔案。請先更新對方。")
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
        }
    }
    /// A file an older peer sent; this version sends files only by copy and paste.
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
}
