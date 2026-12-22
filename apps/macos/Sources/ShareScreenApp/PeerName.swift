/// Names the other computer from what it reported, never from what this side assumes.
enum PeerName {
    static func label(platform: String?) -> String {
        switch platform {
        case "windows": return "Windows"
        case "macos": return "對方 Mac"
        default: return "對方電腦"
        }
    }
    /// Plain OS name for lists, where every row is another computer.
    static func platformName(_ platform: String) -> String {
        platform == "macos" ? "Mac" : platform == "windows" ? "Windows" : "未知系統"
    }
}
