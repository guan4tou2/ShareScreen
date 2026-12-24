import ServiceManagement

/// Opens ShareScreen when the user logs in, through the system's login items.
enum LoginItem {
    enum State: Equatable {
        case on, off
        /// Registered, but the user must allow it in System Settings > General > Login Items.
        case needsApproval
        /// Not running from the installed app bundle, so it cannot be registered.
        case unavailable
    }
    /// The system reports `.notFound` for the main app until it has been registered once, so an
    /// installed app in that state can still be turned on.
    static func state(_ status: SMAppService.Status, installed: Bool) -> State {
        switch status {
        case .enabled: return .on
        case .requiresApproval: return .needsApproval
        case .notRegistered: return .off
        case .notFound: return installed ? .off : .unavailable
        @unknown default: return .unavailable
        }
    }
    static var current: State { state(SMAppService.mainApp.status, installed: InstallationContext.fixedLocation) }
    /// Returns the state afterwards and, when the change failed, a message for the settings page.
    static func set(_ enabled: Bool) -> (state: State, error: String?) {
        do {
            if enabled { try SMAppService.mainApp.register() } else { try SMAppService.mainApp.unregister() }
            return (current, nil)
        } catch {
            return (current, (enabled ? "無法加入登入項目：" : "無法移除登入項目：") + error.localizedDescription)
        }
    }
    static func hint(_ state: State) -> String {
        switch state {
        case .on: return "登入 Mac 後自動開啟 ShareScreen。搭配自動尋找已配對裝置，開機後即可連線。"
        case .off: return "開啟後，登入 Mac 時會自動開啟 ShareScreen。"
        case .needsApproval: return "請到「系統設定」的「一般」>「登入項目」允許 ShareScreen。"
        case .unavailable: return "請從「應用程式」資料夾開啟 ShareScreen 後再設定。"
        }
    }
}
