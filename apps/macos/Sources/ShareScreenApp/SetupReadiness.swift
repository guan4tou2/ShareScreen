import Foundation

/// User-visible next action follows verified runtime state, never a saved
/// “setup completed” flag. Screen capture is optional for keyboard/mouse use.
struct SetupReadiness {
    enum Step: Equatable { case pair, pairing, connect, connecting, arrange, permission, ready, controlling, switching }
    var paired: Bool
    var pairing: Bool = false
    var connection: String
    var arrangementReady: Bool
    var accessibility: Bool
    var controlling: Bool
    var videoPhase: String
    var step: Step {
        if controlling { return .controlling }
        if pairing { return .pairing }
        if !paired { return .pair }
        if !["off", "error", "active"].contains(videoPhase) { return .switching }
        if ["connecting", "reconnecting"].contains(connection) { return .connecting }
        if connection != "connected" { return .connect }
        if !arrangementReady { return .arrange }
        if !accessibility { return .permission }
        return .ready
    }
    var button: String {
        switch step {
        case .pair: return "開始配對"
        case .pairing: return "正在配對…"
        case .connect: return connection == "error" ? "重新連線" : "連線到 Windows"
        case .connecting: return "正在連線…"
        case .arrange: return "確認螢幕排列"
        case .permission: return "設定鍵鼠控制權限"
        case .ready: return "開始鍵鼠控制"
        case .controlling: return "停止鍵鼠控制"
        case .switching: return "正在切換畫面…"
        }
    }
    var explanation: String {
        switch step {
        case .pair: return "在 Windows 開啟 ShareScreen 並顯示配對碼，只需配對一次。"
        case .pairing: return "請留意 Windows 的允許要求；完成前不會接管鍵鼠。"
        case .connect: return "先在 Windows 啟動共享，再連線到已記住的電腦。"
        case .connecting: return "正在驗證已配對的 Windows，尚未接管鍵鼠。"
        case .arrange: return "載入實際螢幕，拖曳到你的排列並按「套用」。"
        case .permission: return "macOS 尚未允許 ShareScreen 控制鍵鼠；授權後回來重新檢查。"
        case .ready: return "已準備好。開始後，游標跨到 Windows 即可操作。"
        case .controlling: return "Ctrl＋Option＋Escape 隨時停止。游標返回 Mac 後恢復本機操作。"
        case .switching: return "正在等待畫面準備或恢復完成，請稍候。"
        }
    }
    var busy: Bool { [.pairing, .connecting, .switching].contains(step) }
}
