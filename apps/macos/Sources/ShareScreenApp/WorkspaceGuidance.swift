import Foundation

/// What the issue banner's button does. The raw value is only its label.
enum IssueAction: String, Equatable {
    case retryConnection = "重試連線"
    case retryExtension = "重試延伸模式"
    case reviewPairing = "查看配對設定"
    case checkUpdates = "檢查更新"
}

struct WorkspaceIssue: Equatable {
    let title: String, detail: String, action: IssueAction
    /// `wireless`: this Mac reaches the network only over Wi-Fi, which some networks isolate.
    static func explain(_ raw: String, wireless: Bool = false) -> Self? {
        if raw.hasPrefix(VersionPolicy.differentPrefix) || raw.hasPrefix(VersionPolicy.unknownPrefix) {
            return Self(title: "兩台電腦的 ShareScreen 版本不同", detail: raw, action: .checkUpdates)
        }
        let value = raw.lowercased()
        if value.contains("clipboard-only-needs-updated-peer") {
            return Self(
                title: "對方無法使用僅剪貼簿模式",
                detail: "請把兩台電腦的 ShareScreen 更新到同一版，或到「\(WorkspaceUI.diagnostics)」頁關閉「下次只連線共用剪貼簿」。",
                action: .retryConnection)
        }
        // Opening failed before any connection: the keychain refused the pairing identity (a
        // denied prompt, or a rebuilt app it no longer recognises), or nothing is paired.
        if value.contains("identity-unavailable") {
            return Self(
                title: "無法讀取這台 Mac 的配對身分",
                detail:
                    "macOS 鑰匙圈拒絕了 ShareScreen 的存取。請按重試，若出現鑰匙圈對話框，輸入 Mac 登入密碼並按「永遠允許」。沒有出現對話框時，打開「鑰匙圈存取」，搜尋 com.sharescreen.session，在「存取控制」允許 ShareScreen。",
                action: .retryConnection)
        }
        if value.contains("not-paired") {
            return Self(title: "尚未與這台電腦配對", detail: "請先到「裝置」頁完成配對，再連線。", action: .reviewPairing)
        }
        if value.contains("trust-unavailable") {
            return Self(
                title: "無法讀取已配對電腦清單", detail: "ShareScreen 的設定資料夾無法讀取。請重新開啟 ShareScreen；若持續發生，請複製診斷摘要回報。",
                action: .retryConnection)
        }
        // The other computer refused this Mac's certificate during the TLS handshake: it revoked
        // the pairing (hardware run 2026-12-24), or was reinstalled with a fresh trust list.
        if RecoveryPolicy.peerRejected(value) {
            return Self(
                title: "對方不再接受這台 Mac",
                detail: "對方可能已撤銷配對，或重新安裝後清除了已配對的電腦。重試無法連線，請在對方按「顯示配對碼」，再到「裝置」頁重新配對。",
                action: .reviewPairing)
        }
        if value.contains("handshake-timeout:tcp") || value.contains("tcp connect:") {
            return Self(
                title: "無法連到對方的共享服務",
                detail: "請確認對方已開始共享、位址正確，並確認系統允許 ShareScreen 接收連線。可改試另一個網路介面。"
                    + (wireless ? "目前的 Wi-Fi 可能不允許裝置互連，若仍無法連線，請改用線材直連或其他網路。" : ""),
                action: .retryConnection)
        }
        if value.contains("handshake-timeout:tls") {
            return Self(title: "裝置身分驗證逾時", detail: "已建立 TCP 連線，請確認對方已解鎖、版本相容，再重試。", action: .retryConnection)
        }
        if value.contains("handshake-timeout:capabilities") {
            return Self(title: "功能協商逾時", detail: "裝置已驗證，請確認對方程式仍有回應。", action: .retryConnection)
        }
        if value.contains("handshake-timeout:resolve") {
            return Self(title: "解析位址逾時", detail: "請改用對方列出的區網 IPv4 位址。", action: .retryConnection)
        }
        if value.contains("handshake-timeout") {
            return Self(
                title: "對方尚未完成安全連線", detail: "請確認對方已解鎖並開始共享。可先重試；若持續失敗，再於對方電腦停止並重新開始共享。",
                action: .retryConnection)
        }
        if value.contains("first-frame") {
            return Self(
                title: "尚未收到延伸桌面的第一張畫面", detail: "連線可能仍正常。請確認對方已解鎖，再重試延伸模式；尚未成功前不會切換畫面。", action: .retryExtension)
        }
        if value.contains("身分不同") || value.contains("trust") || value.contains("fingerprint")
            || value.contains("certificate")
        {
            return Self(title: "電腦身分無法確認", detail: "請核對已配對的電腦。身分不同時不會自動重試或接管輸入。", action: .reviewPairing)
        }
        // This Mac's ShareScreen stopped answering for over 3 seconds (a hang, a debugger, heavy
        // load): the session released input for safety. Nothing is wrong with the other computer.
        if value.contains("controller-unresponsive") {
            return Self(
                title: "這台 Mac 的 ShareScreen 曾暫停回應",
                detail: "為了安全，已釋放輸入並中斷連線。可以直接重試；已開啟自動連線時會自動重新連線，但不會自動恢復控制。",
                action: .retryConnection)
        }
        if value.contains("heartbeat") || value.contains("transport:") || value.contains("write-failed")
            || value.contains("connect-timeout")
        {
            return Self(title: "與對方的連線中斷", detail: "輸入已釋放。請確認兩台電腦與線路就緒，再重試；已開啟自動連線時會尋找原本的電腦。", action: .retryConnection)
        }
        // The peer dropped the socket (TLS without close_notify, a reset): it stopped sharing,
        // restarted, or gave up waiting. Seen on hardware after a long keychain wait on the Mac.
        if RecoveryPolicy.peerClosed(value) {
            return Self(
                title: "對方關閉了連線",
                detail: "對方可能已停止共享、重新啟動 ShareScreen，或等待逾時。請確認對方仍在共享，再重試。",
                action: .retryConnection)
        }
        // A code with no explanation above: say what to do and keep the code for a report.
        if !value.isEmpty, !value.unicodeScalars.contains(where: { (0x4E00...0x9FFF).contains($0.value) }) {
            return Self(
                title: "連線發生未預期的錯誤",
                detail: "請重試。若持續發生，請到「\(WorkspaceUI.diagnostics)」頁複製診斷摘要回報。錯誤代碼：\(Self.code(value))",
                action: .retryConnection)
        }
        return nil
    }
    /// An error code fit for the card: library help links dropped, at most 120 characters.
    static func code(_ value: String) -> String {
        let words = value.split(separator: " ").filter { !$0.hasPrefix("http://") && !$0.hasPrefix("https://") }
        var text = words.joined(separator: " ")
        while text.hasSuffix(":") || text.hasSuffix(" ") { text.removeLast() }
        return String(text.prefix(120))
    }
}

/// Both computers run the same ShareScreen release. Every feature then works the same way on
/// both sides, and the app needs no per-version exceptions.
enum VersionPolicy {
    static let differentPrefix = "兩台電腦的 ShareScreen 版本不同"
    static let unknownPrefix = "對方的 ShareScreen 版本無法辨識"
    static var local: AppRelease? { AppRelease(StreamProfile.release) }
    /// The message to show and disconnect with, or nil when the releases match.
    static func mismatch(peer: String?, local: AppRelease? = local) -> String? {
        guard let local else { return nil }
        guard let peer = AppRelease(peer) else {
            return unknownPrefix + "。請兩台電腦都更新到 \(local.label) 後再連線。"
        }
        return peer == local
            ? nil : differentPrefix + "（本機 \(local.label)，對方 \(peer.label)）。請把兩台更新到同一版後再連線。"
    }
}

struct AppRelease: Equatable, Comparable {
    let major: Int, minor: Int, patch: Int
    init?(_ raw: String?) {
        guard let raw, raw.count <= 40 else { return nil }
        let numbers = raw.hasSuffix("-dev") ? String(raw.dropLast(4)) : raw
        let parts = numbers.split(separator: ".", omittingEmptySubsequences: false)
        guard parts.count == 3, parts.allSatisfy({ !$0.isEmpty && $0.utf8.allSatisfy { (48...57).contains($0) } }),
            let a = Int(parts[0]), let b = Int(parts[1]), let c = Int(parts[2]), max(a, b, c) < 1_000_000
        else { return nil }
        major = a
        minor = b
        patch = c
    }
    static func < (a: Self, b: Self) -> Bool { (a.major, a.minor, a.patch) < (b.major, b.minor, b.patch) }
    var label: String { "\(major).\(minor).\(patch)" }
}

enum RecoveryPolicy {
    /// The other side closed the socket rather than refusing us.
    static func peerClosed(_ value: String) -> Bool {
        let value = value.lowercased()
        return ["peer closed connection", "close_notify", "connection reset", "broken pipe"].contains(
            where: value.contains)
    }
    /// A TLS alert from the other side that refuses our certificate.
    static func peerRejected(_ value: String) -> Bool {
        let value = value.lowercased()
        return [
            "fatal alert: handshakefailure", "fatal alert: badcertificate", "fatal alert: unknownca",
            "fatal alert: certificateunknown", "fatal alert: accessdenied",
        ].contains(where: value.contains)
    }
    static func retryable(_ error: String?) -> Bool {
        guard let error else { return true }
        let value = error.lowercased()
        if peerRejected(value) { return false }
        if ["trust", "certificate", "fingerprint", "protocol", "revok", "locked", "environment", "backend"].contains(
            where: value.contains)
        {
            return false
        }
        return [
            "heartbeat", "tcp connect:", "transport:", "write-failed", "handshake-timeout", "connect-timeout",
            "peer-closed", "controller-unresponsive",
        ]
        .contains(where: value.contains) || peerClosed(value)
    }
}

enum SpeedPreset: String, CaseIterable, Identifiable {
    case slow = "慢", standard = "標準", fast = "快"
    var id: String { rawValue }
    var pointer: Double {
        Double([WorkspaceUI.pointerSlow, WorkspaceUI.pointerStandard, WorkspaceUI.pointerFast][index]) / 10
    }
    var scroll: Double {
        Double([WorkspaceUI.scrollSlow, WorkspaceUI.scrollStandard, WorkspaceUI.scrollFast][index]) / 20
    }
    private var index: Int {
        switch self {
        case .slow: return 0
        case .standard: return 1
        case .fast: return 2
        }
    }
}

struct DisplayPassage: Identifiable {
    let first: String, second: String
    let x1: Double, y1: Double, x2: Double, y2: Double
    var id: String { first + "|" + second }
    static func shared(_ blocks: [AppState.Block]) -> [Self] {
        var result: [Self] = []
        for i in blocks.indices {
            for j in blocks.indices where j > i {
                let a = blocks[i]
                let b = blocks[j]
                let left = max(a.x, b.x)
                let right = min(a.x + a.width, b.x + b.width)
                let top = max(a.y, b.y)
                let bottom = min(a.y + a.height, b.y + b.height)
                if bottom > top && (a.x + a.width == b.x || b.x + b.width == a.x) {
                    let x = a.x + a.width == b.x ? b.x : a.x
                    result.append(
                        Self(
                            first: a.id, second: b.id, x1: Double(x), y1: Double(top), x2: Double(x), y2: Double(bottom)
                        ))
                } else if right > left && (a.y + a.height == b.y || b.y + b.height == a.y) {
                    let y = a.y + a.height == b.y ? b.y : a.y
                    result.append(
                        Self(
                            first: a.id, second: b.id, x1: Double(left), y1: Double(y), x2: Double(right), y2: Double(y)
                        ))
                }
            }
        }
        return result
    }
}
