import Foundation
import ShareScreenFFI

struct RemoteMonitor: Codable, Equatable, Identifiable {
    let id: String
    let name: String
    let x: Int64
    let y: Int64
    let width: Int64
    let height: Int64
    let scale: UInt32
    var is_internal: Bool? = nil
    var connector: String? = nil
    var stable_id: String? = nil
}
struct VideoSnapshot: Decodable {
    let phase: String
    let stream_id: UInt64
    let monitor: String?
    let error: String?
    /// The receiver draws the Mac cursor itself. Absent from older session libraries.
    var cursor_overlay: Bool? = nil
}
struct SessionRoles: Decodable, Equatable {
    let send_input: Bool
    let receive_input: Bool
    let send_video: Bool
    let receive_video: Bool
    let text: Bool
    var textOnly: Bool { text && !send_input && !receive_input && !send_video && !receive_video }
    var summary: String {
        if textOnly { return "僅剪貼簿，鍵鼠與畫面傳送已停用" }
        let input = send_input ? "本機主控" : (receive_input ? "本機接受控制" : "無鍵鼠控制")
        let video = send_video ? "對方可接收畫面" : (receive_video ? "本機可接收畫面" : "無\(WorkspaceUI.macMode)")
        return input + "，" + video
    }
}

/// An update of the Windows app with the installer this Mac carries (peer_update.rs).
struct PeerUpdate: Decodable, Equatable {
    let phase: String
    let version: String
    let build: String
    let size: Int
    let done: Int
    var error: String? = nil

    /// What the Mac says about it, or nil once there is nothing to say.
    var message: String? {
        let short = build.split(separator: "-").dropFirst().first.map { String($0.prefix(7)) } ?? build
        switch phase {
        case "offered":
            return "Windows 的 ShareScreen 比這台 Mac 舊（可更新到 \(version)，\(short)）。在 Windows 首頁按「立即更新」，或在 Windows「設定」開啟自動更新。"
        case "sending":
            return "正在把更新傳到 Windows：\(done * 100 / max(size, 1))%"
        case "sent":
            return "更新已傳到 Windows。Windows 安裝後會自動重新開啟，這台 Mac 會自動重新連線。"
        case "failed":
            return "Windows 更新未完成：\(error ?? "原因不明")"
        default:
            return nil
        }
    }
}

struct SessionSnapshot: Decodable {
    var workspace_request: Int? = nil
    var roles: SessionRoles? = nil
    let state: String
    let error: String?
    let peer_fingerprint: String?
    let monitors: [RemoteMonitor]
    var network: NetworkSnapshot? = nil
    var video: VideoSnapshot? = nil
    var video_supported: Bool? = nil
    var peer_app_version: String? = nil
    /// What the peer's video receiver decodes; nil until connected or without a receiver.
    var peer_video_caps: PeerVideoCapabilities? = nil
    var update: PeerUpdate? = nil
    /// Windows is locked: control and screens pause, the connection stays.
    var peer_locked: Bool? = nil
    /// "macos" or "windows" from 0.14.11 peers; nil for older peers.
    var peer_platform: String? = nil
    /// The peer's computer name from its Hello (0.15 and later), already filtered by the session.
    var peer_display_name: String? = nil
    /// The agent can share plain-text clipboard content. Absent from older session libraries.
    var images_enabled: Bool? = nil
    var clipboard_supported: Bool? = nil
}

/// An input event in the shape of the session's typed entry points. Built from the same
/// dictionary the JSON entry takes; nil when the event is of another kind or a field is
/// missing or out of range, so it goes through the JSON entry and fails or succeeds there.
enum TypedInput: Equatable {
    case move(monitor: String, x: Int64, y: Int64)
    case button(right: Bool, down: Bool)
    case key(vk: UInt32, down: Bool)
    case scroll(horizontal: Bool, delta: Int64)

    init?(_ event: [String: Any]) {
        func int(_ key: String) -> Int64? { (event[key] as? NSNumber)?.int64Value }
        switch event["kind"] as? String {
        case "move":
            guard let monitor = event["monitor"] as? String, let x = int("x"), let y = int("y") else { return nil }
            self = .move(monitor: monitor, x: x, y: y)
        case "button":
            guard let down = event["down"] as? Bool else { return nil }
            switch event["button"] as? String {
            case "left": self = .button(right: false, down: down)
            case "right": self = .button(right: true, down: down)
            default: return nil
            }
        case "key":
            guard let down = event["down"] as? Bool, let vk = int("vk"), let code = UInt32(exactly: vk) else {
                return nil
            }
            self = .key(vk: code, down: down)
        case "scroll":
            guard let horizontal = event["horizontal"] as? Bool, let delta = int("delta") else { return nil }
            self = .scroll(horizontal: horizontal, delta: delta)
        default:
            return nil
        }
    }
}

/// All handle operations run on the main run loop. FFI send must only try_send.
final class SessionBridge {
    private var handle: OpaquePointer?
    let directory: String
    init(directory: String) { self.directory = directory }
    private func string(_ pointer: UnsafeMutablePointer<CChar>?) -> String {
        guard let pointer else { return "{\"ok\":false,\"error\":\"session returned no result\"}" }
        defer { ss_session_string_free(pointer) }
        return String(cString: pointer)
    }
    func identity() -> [String: Any] {
        object(directory.withCString { string(ss_session_init_identity($0)) })
    }
    func revoke(fingerprint: String) -> [String: Any] {
        object(directory.withCString { dir in fingerprint.withCString { string(ss_session_revoke(dir, $0)) } })
    }
    private func object(_ json: String) -> [String: Any] {
        guard let data = json.data(using: .utf8),
            let parsed = try? JSONSerialization.jsonObject(with: data) as? [String: Any]
        else {
            return ["ok": false, "error": "session reply malformed"]
        }
        return parsed
    }
    @discardableResult
    func deskCommand(_ action: Int32, _ payload: [Any]? = nil) -> Bool {
        guard let handle else { return false }
        var json = "null"
        if let payload {
            guard let data = try? JSONSerialization.data(withJSONObject: payload) else { return false }
            json = String(decoding: data, as: UTF8.self)
        }
        return json.withCString { ss_desk_command(handle, action, $0) == 1 }
    }
    /// Tells Windows whether its own mouse and keyboard drive this Mac's pointer; false when it cannot.
    func sharedPointer(active: Bool, onPeer: Bool) -> Bool {
        guard let handle else { return false }
        return ss_session_shared_pointer(handle, active ? 1 : 0, onPeer ? 1 : 0) == 1
    }
    /// Points the session at the pipe it writes to when Windows's input arrives; -1 stops.
    func sharedNotify(fd: Int32) {
        guard let handle else { return }
        ss_session_shared_notify(handle, fd)
    }
    /// Input from Windows's own devices since the last call, `[kind, a, b]` (shared.rs).
    func sharedEvents() -> [[Int]] {
        guard let handle, let pointer = ss_session_shared_events(handle) else { return [] }
        return (try? JSONDecoder().decode([[Int]].self, from: Data(string(pointer).utf8))) ?? []
    }
    /// Bumped by every connect and disconnect, so a late connect result is dropped.
    private var generation = 0
    /// True while `connect` loads the identity and opens the session on a background queue.
    private(set) var isOpening = false
    /// When the current open began; opening normally takes milliseconds.
    private(set) var openingSince: Date?
    /// Why the last open failed before any connection existed (see `ss_session_open_error`).
    private(set) var openError: String?
    /// Opening loads the identity from the keychain, which can wait on a system prompt, so it
    /// runs off the main thread. The handle is installed on the main thread when it is ready.
    func connect(address: String) {
        disconnect()
        generation += 1
        let ticket = generation
        let directory = directory
        isOpening = true
        openingSince = Date()
        openError = nil
        DispatchQueue.global(qos: .userInitiated).async {
            let opened = directory.withCString { dir in
                address.withCString { ss_session_connect_mode(dir, $0, 0) }
            }
            // Read on the opening thread: the reason is kept per thread.
            var reason: String?
            if opened == nil, let pointer = ss_session_open_error() {
                reason = String(cString: pointer)
                ss_session_string_free(pointer)
            }
            let bits = UInt(bitPattern: opened)
            DispatchQueue.main.async { [weak self] in
                let opened = OpaquePointer(bitPattern: bits)
                guard let self, self.generation == ticket else {
                    if let opened {
                        ss_session_stop(opened)
                        ss_session_free(opened)
                    }
                    return
                }
                self.isOpening = false
                self.openingSince = nil
                self.openError = reason
                self.handle = opened
            }
        }
    }
    func discoveryProbe(address: String, fingerprint: String) -> LinkProbeBridge? {
        guard
            let handle = directory.withCString({ dir in
                address.withCString { addr in fingerprint.withCString { ss_discovery_probe_start(dir, addr, $0) } }
            })
        else { return nil }
        return LinkProbeBridge(handle: handle)
    }
    /// Races the paired computer's addresses; the first that proves to be it wins.
    func linkRace(_ round: [LinkCandidate], fingerprint: String) -> LinkProbeBridge? {
        let json = LinkCandidate.raceJSON(round)
        guard
            let handle = directory.withCString({ dir in
                json.withCString { list in fingerprint.withCString { ss_link_race_start(dir, list, $0) } }
            })
        else { return nil }
        return LinkProbeBridge(handle: handle)
    }
    func probe(address: String) -> LinkProbeBridge? {
        guard let handle, let probe = address.withCString({ ss_link_probe_start(handle, $0) }) else { return nil }
        return LinkProbeBridge(handle: probe)
    }
    func status() -> SessionSnapshot? {
        guard let handle else { return nil }
        let json = string(ss_session_status(handle))
        return json.data(using: .utf8).flatMap { try? JSONDecoder().decode(SessionSnapshot.self, from: $0) }
    }
    /// Moves, buttons, keys and scrolls go through the typed entry points (no JSON per event);
    /// anything else, such as release_all, through the JSON entry.
    @discardableResult
    func send(_ event: [String: Any]) -> Bool {
        guard let handle else { return false }
        if let typed = TypedInput(event) {
            switch typed {
            case .move(let monitor, let x, let y):
                return monitor.withCString { ss_session_send_move(handle, $0, x, y) } == 0
            case .button(let right, let down): return ss_session_send_button(handle, right ? 1 : 0, down) == 0
            case .key(let vk, let down): return ss_session_send_key(handle, vk, down) == 0
            case .scroll(let horizontal, let delta): return ss_session_send_scroll(handle, horizontal, delta) == 0
            }
        }
        guard let data = try? JSONSerialization.data(withJSONObject: event),
            let json = String(data: data, encoding: .utf8)
        else { return false }
        return object(json.withCString { string(ss_session_send(handle, $0)) })["ok"] as? Bool == true
    }
    func prepareStream(monitor: String, profile: StreamProfile = StreamProfile()) -> UInt64? {
        guard let handle else { return nil }
        let reply = object(
            monitor.withCString {
                string(
                    ss_prepare_profile(
                        handle, $0, UInt32(profile.width), UInt32(profile.pixelHeight), UInt32(profile.fps),
                        (profile.hevc ? 1 : 0) | (profile.inter == true ? 2 : 0) | (profile.fullRange == true ? 4 : 0)))
            })
        return reply["ok"] as? Bool == true ? (reply["stream_id"] as? NSNumber)?.uint64Value : nil
    }
    func stopStream() { if let handle { _ = string(ss_stream_stop(handle)) } }
    /// Switches clipboard sharing on or off for this session. False when the agent does not support it.
    func clipboardEnable(_ enabled: Bool) -> Bool {
        guard let handle else { return false }
        return ss_clipboard_enable(handle, enabled ? 1 : 0) == 1
    }
    /// Hands over text the user copied. False when it will not be sent.
    func requestImages(_ enabled: Bool) { if let handle { _ = ss_image_sync(handle, enabled ? 1 : 0) } }
    func sendAttachment(_ wire: String) -> Bool {
        guard let handle else { return false }
        return wire.withCString { ss_attachment_offer(handle, $0) == 1 }
    }
    /// Queues a file on disk. Nil on success, otherwise why not.
    func sendFile(_ url: URL) -> String? {
        guard let handle else { return "未連線" }
        let error = url.path.withCString { path in
            url.lastPathComponent.withCString { name in ss_file_offer(handle, path, name) }
        }
        guard let error else { return nil }
        defer { ss_session_string_free(error) }
        return String(cString: error)
    }
    /// Received files, progress and the latest problem.
    func files() -> FileQueue? {
        guard let handle, let pointer = ss_files_json(handle) else { return nil }
        defer { ss_session_string_free(pointer) }
        return try? JSONDecoder().decode(FileQueue.self, from: Data(String(cString: pointer).utf8))
    }
    /// Saves received file `id` to `url`, or discards it when `url` is nil. Nil on success.
    func takeFile(_ id: UInt64, to url: URL?) -> String? {
        guard let handle else { return "未連線" }
        let error =
            if let url {
                url.path.withCString { ss_file_take(handle, id, $0) }
            } else {
                ss_file_take(handle, id, nil)
            }
        guard let error else { return nil }
        defer { ss_session_string_free(error) }
        return String(cString: error)
    }
    func takeAttachment() -> String? {
        guard let handle, let ptr = ss_attachment_take(handle) else { return nil }
        return string(ptr)
    }
    func clipboardOffer(_ text: String) -> Bool {
        guard let handle else { return false }
        return text.withCString { ss_clipboard_offer(handle, $0) } == 1
    }
    /// Text copied on Windows since the last call.
    func clipboardTake() -> String? {
        guard let handle, let pointer = ss_clipboard_take(handle) else { return nil }
        defer { ss_session_string_free(pointer) }
        return String(cString: pointer)
    }
    /// A cursor sender with its own session reference, usable from any thread.
    func cursorChannel() -> CursorChannel? {
        guard let handle, let sender = ss_cursor_sender_create(handle) else { return nil }
        return CursorChannel(handle: sender)
    }
    func videoSender(stream: UInt64) -> VideoSender? {
        guard let handle, let sender = ss_video_sender_create(handle, stream) else { return nil }
        return VideoSender(handle: sender)
    }
    func disconnect() {
        generation += 1
        isOpening = false
        openingSince = nil
        if let handle {
            ss_session_stop(handle)
            ss_session_free(handle)
        }
        handle = nil
    }
    deinit { disconnect() }
}

/// Sends cursor overlay updates. Both methods return false when nothing was
/// queued: no overlay negotiated, the stream is closed, or the queue is full.
final class CursorChannel {
    private let handle: UnsafeMutableRawPointer
    init(handle: UnsafeMutableRawPointer) { self.handle = handle }
    func position(_ position: CursorOverlay.Position, visible: Bool) -> Bool {
        ss_cursor_sender_position(handle, position.x, position.y, visible ? 1 : 0) == 1
    }
    func picture(_ picture: CursorOverlay.Picture) -> Bool {
        picture.bgra.withUnsafeBytes { bytes in
            ss_cursor_sender_image(
                handle, UInt32(picture.width), UInt32(picture.height), UInt32(picture.hotX), UInt32(picture.hotY),
                bytes.bindMemory(to: UInt8.self).baseAddress, bytes.count) == 1
        }
    }
    deinit { ss_cursor_sender_free(handle) }
}
final class VideoSender {
    private let handle: UnsafeMutableRawPointer
    init(handle: UnsafeMutableRawPointer) { self.handle = handle }
    var ready: Bool { ss_video_sender_ready(handle) == 1 }
    /// The receiver asked for a key frame; true once per request.
    func takeRefresh() -> Bool { ss_video_sender_take_refresh(handle) == 1 }
    func send(_ data: Data, frame: UInt64) -> Bool {
        data.withUnsafeBytes {
            ss_video_sender_frame(handle, $0.bindMemory(to: UInt8.self).baseAddress, data.count, frame) == 1
        }
    }
    deinit { ss_video_sender_free(handle) }
}
