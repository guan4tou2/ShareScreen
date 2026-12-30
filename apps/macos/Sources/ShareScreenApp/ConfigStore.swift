// 版本化設定儲存（F11/F12）。
//
// - 預設位置：~/Library/Application Support/ShareScreen/config-v1.json
//   可用環境變數 SHARESCREEN_CONFIG_PATH 指定測試路徑。
// - 寫入是原子的：先寫 tmp 再 rename。
// - 載入分三種結果：找到合法 / 找不到 / 破損（含明確錯誤訊息）。
import Darwin
import Foundation

/// 版本化設定 v1。`layout` 內容與 core `ArrangeLayout` serde 相容。
public struct StoredConfigV1: Codable, Equatable {
    public static let version = 1

    public var version: Int = 1
    public var savedAt: UInt64?
    public var layout: String?  // blocks JSON 字串（與 ArrangeLayout 對應）

    public var displayBindings: [String: String]?
    public var displayNames: [String: String]?
    public var receiverStableID: String?
    public var pairedPeer: String?
    public var lastAddress: String?
    public var automaticConnection: Bool?
    /// Resume control or the extended desktop after an automatic reconnect. Off unless chosen.
    public var resumeControlAutomatically: Bool?
    /// The Windows computer's own mouse and keyboard drive this Mac's pointer. Missing means on.
    public var sharedPeerInput: Bool?
    /// Rules that keep the pointer on the Mac at an edge to the other computer. Missing means defaults.
    var edgeCrossing: EdgeCrossingGuard.Settings?
    public var inputMethodShortcut: String?
    // Legacy 0.6.3–0.6.5 setting: retained on save, no longer drives native motion.
    public var extensionPointerGain: Double?
    public var pointerGain: Double?
    public var scrollGain: Double?
    /// Speed of Windows's own mouse on the shared pointer. Missing means the default.
    public var sharedMouseGain: Double?
    public var preferredMode: String?
    public var peerName: String?
    /// Share plain-text clipboard content with the paired Windows. Missing means on.
    public var clipboardSync: Bool?
    /// Peer standby (0.15): "ask" (missing), "auto" or "off".
    public var standbyMode: String?
    /// Standby also accepts the other computer's screen. Missing means off.
    public var standbyVideo: Bool?
    /// Status notices and the landing ring. Missing means on.
    public var statusHints: Bool?

    var deviceProfiles: [String: DeviceProfile]?
    var streamProfile: StreamProfile?
    var inputOptions: InputOptions?
    enum CodingKeys: String, CodingKey {
        case version
        case displayBindings = "display_bindings"
        case displayNames = "display_names"
        case receiverStableID = "receiver_stable_id"
        case pairedPeer = "paired_peer"
        case lastAddress = "last_address"
        case automaticConnection = "automatic_connection"
        case resumeControlAutomatically = "resume_control_automatically"
        case sharedPeerInput = "shared_peer_input"
        case edgeCrossing = "edge_crossing"
        case inputMethodShortcut = "input_method_shortcut"
        case extensionPointerGain = "extension_pointer_gain"
        case pointerGain = "pointer_gain"
        case scrollGain = "scroll_gain"
        case sharedMouseGain = "shared_mouse_gain"
        case preferredMode = "preferred_mode"
        case peerName = "peer_name"
        case clipboardSync = "clipboard_sync"
        case standbyMode = "standby_mode"
        case standbyVideo = "standby_video"
        case statusHints = "status_hints"
        case savedAt = "saved_at"
        case layout, deviceProfiles, streamProfile, inputOptions
    }
}

public enum ConfigStoreError: Error, CustomStringConvertible {
    case mkdirFailed(String)
    case writeFailed(String)
    case corrupt(String)

    public var description: String {
        switch self {
        case let .mkdirFailed(reason): return "無法建立設定資料夾：\(reason)"
        case let .writeFailed(reason): return "無法寫入設定（原子 rename 失敗？）：\(reason)"
        case let .corrupt(reason): return "設定檔破損：\(reason)"
        }
    }
}

public enum LoadedConfig: Equatable, CustomStringConvertible {
    case found(StoredConfigV1)
    case missing
    case corrupt(String)

    public var description: String {
        switch self {
        case let .found(cfg): return "配置 v\(cfg.version)"
        case .missing: return "無已保存設定"
        case let .corrupt(m): return "破損（\(m)）"
        }
    }
}

/// 純邏輯儲存層（路徑可注入；便於單元測試）。
public struct ConfigStore {
    public var directory: String

    /// 以環境變數設定測試路徑；否則使用 Application Support 預設位置。
    public static func defaultDirectory() -> String {
        if let env = ProcessInfo.processInfo.environment["SHARESCREEN_CONFIG_PATH"] {
            return env
        }
        let home = FileManager.default.homeDirectoryForCurrentUser
        return
            home
            .appendingPathComponent("Library/Application Support/ShareScreen")
            .path
    }

    public init(directory: String = ConfigStore.defaultDirectory()) {
        self.directory = directory
    }

    public var fileURL: URL {
        URL(fileURLWithPath: directory).appendingPathComponent("config-v1.json")
    }

    /// 原子寫入（tmp ＋ 同目錄 rename；同檔系統 rename 為原子操作，
    /// 且 macOS `rename(2)` 在目標存在時直接覆蓋）。
    @discardableResult
    public mutating func save(_ cfg: StoredConfigV1) throws -> String {
        guard cfg.version == StoredConfigV1.version else {
            throw ConfigStoreError.corrupt("嘗試寫入未知版本 \(cfg.version)")
        }
        try ConfigStore.ensureDir(directory)
        let payload = try ConfigStore.encode(cfg)
        let baseName = fileURL.lastPathComponent
        let tmp = URL(fileURLWithPath: directory)
            .appendingPathComponent(".tmp.\(baseName).\(UUID().uuidString)")
        if !FileManager.default.createFile(atPath: tmp.path, contents: payload) {
            throw ConfigStoreError.writeFailed("create(tmp) failed: \(tmp.path)")
        }
        let rc = tmp.path.withCString { src -> Int32 in
            fileURL.path.withCString { dst -> Int32 in
                rename(src, dst)
            }
        }
        guard rc == 0 else {
            // 清理 tmp，避免堆積
            try? FileManager.default.removeItem(at: tmp)
            throw ConfigStoreError.writeFailed(
                "rename failed (errno \(errno))：\(String(cString: strerror(errno)))"
            )
        }
        return fileURL.path
    }

    /// 原子寫入（tmp + rename；Home 內自帶 tmp）。回傳寫入實際路徑。
    public static func encode(_ cfg: StoredConfigV1) throws -> Data {
        let enc = JSONEncoder()
        enc.outputFormatting = [.prettyPrinted, .sortedKeys]
        return try enc.encode(cfg)
    }

    public static func decode(_ data: Data) throws -> StoredConfigV1 {
        let dec = JSONDecoder()
        dec.keyDecodingStrategy = .useDefaultKeys
        let cfg = try dec.decode(StoredConfigV1.self, from: data)
        guard cfg.version == StoredConfigV1.version else {
            throw ConfigStoreError.corrupt("不支援的版本 \(cfg.version)")
        }
        return cfg
    }

    public static func parse(data: Data) -> LoadedConfig {
        do {
            return .found(try decode(data))
        } catch DecodingError.keyNotFound(let k, _) {
            return .corrupt("缺少欄位 \(k.stringValue)")
        } catch DecodingError.typeMismatch(let t, let c) {
            let path = c.codingPath.map { $0.stringValue }.joined(separator: "/")
            return .corrupt("型別不符 \(t) 於 path \(path)")
        } catch {
            return .corrupt(error.localizedDescription)
        }
    }

    /// 讀取配置（missing／corrupt 分明）。
    public func load() -> LoadedConfig {
        let fm = FileManager.default
        guard let data = fm.contents(atPath: fileURL.path) else {
            return .missing
        }
        guard !data.isEmpty else {
            return .corrupt("檔案為空")
        }
        return ConfigStore.parse(data: data)
    }

    /// 破損時的安全回復：以「安全預設」覆寫。
    @discardableResult
    public mutating func restoreSafeDefault(layoutJSON: String) throws -> StoredConfigV1 {
        var cfg = StoredConfigV1()
        cfg.layout = layoutJSON
        try save(cfg)
        return cfg
    }

    static func ensureDir(_ dir: String) throws {
        try FileManager.default.createDirectory(
            atPath: dir,
            withIntermediateDirectories: true,
            attributes: [.posixPermissions: 0o700]
        )
    }
}

/// 布局原始 JSON（blocks）操作：純狀態機，不碰 FFI，可單元測試。
public struct LayoutState: Equatable {
    public var baseline: String  // 上次套用（或讀盘）佈局
    public var working: String  // 編輯中佈局

    public init(baseline: String = "{}", working: String?) {
        self.baseline = baseline
        self.working = working ?? baseline
    }

    /// 套用成功後 commit baseline。
    public mutating func commit() {
        baseline = working
    }

    /// 取消：回到上次套用值。
    public mutating func cancel() {
        working = baseline
    }

    /// 還原預設：只改 working，不改 baseline（取消應回先前套用值）。
    public mutating func restoreDefault(_ defaultLayoutJSON: String) {
        working = defaultLayoutJSON
    }

    /// 取代 working（例如 FFI drag 回傳）。
    public mutating func replaceWorking(_ json: String) {
        working = json
    }
}
