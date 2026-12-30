import AppKit
import SwiftUI

/// Copy and paste of files (0.15), from `ss_paste_json`. A copy only announces names and
/// sizes; the files move when someone pastes.
struct PasteState: Decodable, Equatable {
    struct File: Decodable, Equatable {
        let name: String
        let size: UInt64
    }
    struct Status: Decodable, Equatable {
        var phase = "idle"
        var transfer: UInt64 = 0
        var names: [String] = []
        var done = 0
        var paths: [String] = []
        var error: String?
    }
    var available = false
    var local = false
    var remote: [File]?
    var remote_transfer: UInt64?
    var status = Status()
    var progress = FileQueue.Progress()
}

/// Which keys paste, and whether a paste should move files first. Pure, for tests.
enum FilePasteGate {
    static let vKey: UInt16 = 9
    /// ⌘V on this Mac, with no other modifier.
    static func isMacPaste(code: UInt16, flags: CGEventFlags) -> Bool {
        code == vKey && flags.contains(.maskCommand)
            && flags.intersection([.maskShift, .maskAlternate, .maskControl]).isEmpty
    }
    /// V while the keys held on Windows, after mapping, are only Ctrl: Ctrl+V there.
    static func isWindowsPaste(code: UInt16, heldOnWindows mapped: Set<UInt16>) -> Bool {
        code == vKey && !mapped.isEmpty && mapped.isSubset(of: [59, 62])
    }
    /// A paste here fetches the files Windows announced, unless someone copied on this Mac since
    /// (`changeCount` differs from the one noted when Windows announced them).
    static func fetchesFromWindows(_ state: PasteState, notedChange: Int?, changeCount: Int) -> Bool {
        state.available && state.remote?.isEmpty == false && notedChange == changeCount
            && !busy(state.status.phase)
    }
    /// A paste on Windows sends this Mac's announced files first.
    static func pushesToWindows(_ state: PasteState, holdsFiles: Bool) -> Bool {
        state.available && state.local && holdsFiles && !busy(state.status.phase)
    }
    static func busy(_ phase: String) -> Bool { phase == "receiving" || phase == "sending" }
}

/// What a paste in progress waits for.
enum PendingPaste: Equatable {
    /// Files from Windows for a paste on this Mac.
    case onMac(UInt64)
    /// This Mac's files for a paste on Windows.
    case onWindows(UInt64)
}

/// A small floating window with the paste's progress. It never takes focus, so the paste goes
/// to the app the person was using.
final class PasteProgressPanel {
    private var panel: NSPanel?
    func show(_ app: AppState) {
        if panel == nil {
            let panel = NSPanel(
                contentRect: NSRect(x: 0, y: 0, width: 340, height: 120),
                styleMask: [.titled, .nonactivatingPanel, .utilityWindow], backing: .buffered, defer: true)
            panel.title = "貼上檔案"
            panel.level = .floating
            panel.isReleasedWhenClosed = false
            panel.becomesKeyOnlyIfNeeded = true
            panel.hidesOnDeactivate = false
            panel.contentView = NSHostingView(rootView: PasteProgressView(app: app))
            if let screen = NSScreen.main?.visibleFrame {
                panel.setFrameTopLeftPoint(NSPoint(x: screen.maxX - 360, y: screen.maxY - 20))
            }
            self.panel = panel
        }
        panel?.orderFrontRegardless()
    }
    func close() { panel?.orderOut(nil) }
}

struct PasteProgressView: View {
    @ObservedObject var app: AppState
    private var status: PasteState.Status { app.paste.status }
    private var fraction: Double? {
        let p = app.paste.progress
        let done: UInt32
        let total: UInt32
        switch status.phase {
        case "receiving": (done, total) = (p.received, p.receive_total)
        case "sending": (done, total) = (p.sent, p.send_total)
        // The bytes are here and only the paste itself is left.
        default: return 1
        }
        return total == 0 ? nil : min(1, Double(done) / Double(total))
    }
    private var title: String {
        let count = max(status.names.count, 1)
        let what = count == 1 ? "「\(status.names.first ?? "檔案")」" : " \(count) 個檔案"
        switch status.phase {
        case "receiving": return "正在從 Windows 取得\(what)"
        case "sending": return "正在把\(what)傳到 Windows"
        case "failed": return "貼上失敗"
        default: return "正在貼上\(what)"
        }
    }
    var body: some View {
        VStack(alignment: .leading, spacing: 8) {
            Text(title).font(.headline).lineLimit(1).truncationMode(.middle)
            if status.phase == "failed" {
                Text(status.error ?? "未知原因").font(.callout).foregroundStyle(.secondary).lineLimit(2)
            } else {
                ProgressView(value: fraction ?? 0).opacity(fraction == nil ? 0.4 : 1)
                Text(
                    status.names.count > 1
                        ? "第 \(min(status.done + 1, status.names.count)) 個，共 \(status.names.count) 個" : " "
                )
                .font(.caption).foregroundStyle(.secondary).monospacedDigit()
            }
            HStack {
                Spacer()
                if status.phase == "failed" {
                    Button("關閉") { app.dismissPaste() }
                } else {
                    Button("取消") { app.cancelPaste() }
                }
            }
        }
        .padding(14).frame(width: 340)
    }
}
