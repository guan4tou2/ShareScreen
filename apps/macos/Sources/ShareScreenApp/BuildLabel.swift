import Foundation

/// The build this app came from, as build_all.sh names it: `<commit time>-<commit>[-d<build time>]`.
enum BuildLabel {
    static var current: String? { Bundle.main.object(forInfoDictionaryKey: "ShareScreenBuild") as? String }

    /// "9116e4f，2026-12-24" — and a note when the build had uncommitted changes. Nil when unknown.
    static func text(_ build: String?) -> String? {
        guard let build else { return nil }
        let parts = build.split(separator: "-")
        guard parts.count >= 2, let time = TimeInterval(parts[0]), parts[1].count >= 7,
            parts[1].allSatisfy(\.isHexDigit)
        else { return nil }
        let formatter = DateFormatter()
        formatter.locale = Locale(identifier: "en_US_POSIX")
        formatter.dateFormat = "yyyy-MM-dd"
        let day = formatter.string(from: Date(timeIntervalSince1970: time))
        let dirty = parts.count > 2 && parts[2].hasPrefix("d") ? "，含未提交變更" : ""
        return "建置 \(parts[1].prefix(7))，\(day)\(dirty)"
    }
}
