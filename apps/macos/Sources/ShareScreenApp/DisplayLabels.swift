import Foundation

/// Presentation names never replace display IDs or authenticated device bindings.
enum DisplayLabels {
    static func name(raw: String, windows: Bool, internalDisplay: Bool?, external: Bool, hostName: String) -> String {
        let trimmed = raw.trimmingCharacters(in: .whitespacesAndNewlines)
        let systemName =
            trimmed.isEmpty || trimmed.hasPrefix("CGDisplay#")
            || trimmed.uppercased().contains("DISPLAY") && trimmed.contains("\\")
        if !systemName { return trimmed }
        if windows {
            if internalDisplay == true { return "Windows 筆電" }
            return external ? "Windows 外接螢幕" : "Windows 螢幕"
        }
        let host = hostName.lowercased().replacingOccurrences(of: "-", with: " ")
        if host.contains("macbook pro") { return "MacBook Pro" }
        if host.contains("macbook air") { return "MacBook Air" }
        return "Mac 螢幕"
    }
}
