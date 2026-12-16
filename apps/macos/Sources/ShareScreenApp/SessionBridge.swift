import Foundation

@_silgen_name("ss_session_clear_cached_secrets")
func ss_session_clear_cached_secrets()

@_silgen_name("ss_session_init_identity")
func ss_session_init_identity(_ directory: UnsafePointer<CChar>) -> UnsafeMutablePointer<CChar>?
@_silgen_name("ss_session_trust")
func ss_session_trust(
    _ directory: UnsafePointer<CChar>, _ certificate: UnsafePointer<CChar>, _ fingerprint: UnsafePointer<CChar>
) -> UnsafeMutablePointer<CChar>?
@_silgen_name("ss_session_revoke")
func ss_session_revoke(_ directory: UnsafePointer<CChar>, _ fingerprint: UnsafePointer<CChar>) -> UnsafeMutablePointer<
    CChar
>?
@_silgen_name("ss_receive_input")
func ss_receive_input(
    _ directory: UnsafePointer<CChar>, _ address: UnsafePointer<CChar>, _ peer: UnsafePointer<CChar>, _ width: UInt32,
    _ height: UInt32
) -> UnsafeMutableRawPointer?
@_silgen_name("ss_receive_events")
func ss_receive_events(_ handle: UnsafeMutableRawPointer) -> UnsafeMutablePointer<CChar>?
@_silgen_name("ss_session_connect_mode")
func ss_session_connect_mode(_ directory: UnsafePointer<CChar>, _ address: UnsafePointer<CChar>, _ clipboardOnly: Int32)
    -> UnsafeMutableRawPointer?
@_silgen_name("ss_session_status")
func ss_session_status(_ handle: UnsafeMutableRawPointer?) -> UnsafeMutablePointer<CChar>?
@_silgen_name("ss_session_send")
func ss_session_send(_ handle: UnsafeMutableRawPointer?, _ json: UnsafePointer<CChar>) -> UnsafeMutablePointer<CChar>?
@_silgen_name("ss_session_stop")
func ss_session_stop(_ handle: UnsafeMutableRawPointer?)
@_silgen_name("ss_session_free")
func ss_session_free(_ handle: UnsafeMutableRawPointer?)
@_silgen_name("ss_session_string_free")
func ss_session_string_free(_ pointer: UnsafeMutablePointer<CChar>?)
@_silgen_name("ss_input_route_step")
func ss_input_route_step(_ input: UnsafePointer<CChar>) -> UnsafeMutablePointer<CChar>?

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
        if textOnly { return "僅剪貼簿 · 鍵鼠與畫面傳送已停用" }
        let input = send_input ? "Mac 主控" : (receive_input ? "Mac 接收控制" : "無鍵鼠控制")
        let video = send_video ? "Windows 可接收畫面" : (receive_video ? "Mac 可接收畫面" : "無延伸畫面")
        return input + " · " + video
    }
}

struct SessionSnapshot: Decodable {
    var roles: SessionRoles? = nil
    let state: String
    let error: String?
    let peer_fingerprint: String?
    let monitors: [RemoteMonitor]
    var network: NetworkSnapshot? = nil
    var video: VideoSnapshot? = nil
    var video_supported: Bool? = nil
    var peer_app_version: String? = nil
    /// The agent can share plain-text clipboard content. Absent from older session libraries.
    var images_enabled: Bool? = nil
    var clipboard_supported: Bool? = nil
}

/// All handle operations run on the main run loop. FFI send must only try_send.
final class SessionBridge {
    private var handle: UnsafeMutableRawPointer?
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
    func trust(certificate: String, fingerprint: String) -> [String: Any] {
        object(
            directory.withCString { dir in
                certificate.withCString { cert in
                    fingerprint.withCString { fp in
                        string(ss_session_trust(dir, cert, fp))
                    }
                }
            })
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
    func receive(address: String, peer: String, bounds: CGRect) -> Bool {
        disconnect()
        guard let width = UInt32(exactly: bounds.width), let height = UInt32(exactly: bounds.height) else {
            return false
        }
        handle = directory.withCString { dir in
            address.withCString { addr in
                peer.withCString { fp in
                    ss_receive_input(dir, addr, fp, width, height)
                }
            }
        }
        return handle != nil
    }
    func receivedEvents() -> [[Int]] {
        guard let handle, let pointer = ss_receive_events(handle) else { return [] }
        return (try? JSONDecoder().decode([[Int]].self, from: Data(string(pointer).utf8))) ?? []
    }
    func connect(address: String, clipboardOnly: Bool) {
        disconnect()
        handle = directory.withCString { dir in
            address.withCString { ss_session_connect_mode(dir, $0, clipboardOnly ? 1 : 0) }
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
    func probe(address: String) -> LinkProbeBridge? {
        guard let handle, let probe = address.withCString({ ss_link_probe_start(handle, $0) }) else { return nil }
        return LinkProbeBridge(handle: probe)
    }
    func status() -> SessionSnapshot? {
        guard let handle else { return nil }
        let json = string(ss_session_status(handle))
        return json.data(using: .utf8).flatMap { try? JSONDecoder().decode(SessionSnapshot.self, from: $0) }
    }
    @discardableResult
    func send(_ event: [String: Any]) -> Bool {
        guard let handle, let data = try? JSONSerialization.data(withJSONObject: event),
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
                        handle, $0, UInt32(profile.width), UInt32(profile.height), UInt32(profile.fps),
                        profile.hevc ? 1 : 0))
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
        if let handle {
            ss_session_stop(handle)
            ss_session_free(handle)
        }
        handle = nil
    }
    deinit { disconnect() }
}

@_silgen_name("ss_prepare_profile")
func ss_prepare_profile(
    _ handle: UnsafeMutableRawPointer?, _ monitor: UnsafePointer<CChar>, _ w: UInt32, _ h: UInt32, _ fps: UInt32,
    _ hevc: Int32
) -> UnsafeMutablePointer<CChar>?
@_silgen_name("ss_stream_prepare")
func ss_stream_prepare(_ handle: UnsafeMutableRawPointer?, _ monitor: UnsafePointer<CChar>) -> UnsafeMutablePointer<
    CChar
>?
@_silgen_name("ss_stream_stop")
func ss_stream_stop(_ handle: UnsafeMutableRawPointer?) -> UnsafeMutablePointer<CChar>?
@_silgen_name("ss_image_sync")
func ss_image_sync(_ handle: UnsafeMutableRawPointer?, _ enabled: Int32) -> Int32
@_silgen_name("ss_attachment_offer")
func ss_attachment_offer(_ handle: UnsafeMutableRawPointer?, _ wire: UnsafePointer<CChar>) -> Int32
@_silgen_name("ss_attachment_take")
func ss_attachment_take(_ handle: UnsafeMutableRawPointer?) -> UnsafeMutablePointer<CChar>?
@_silgen_name("ss_clipboard_enable")
func ss_clipboard_enable(_ handle: UnsafeMutableRawPointer?, _ enabled: Int32) -> Int32
@_silgen_name("ss_clipboard_offer")
func ss_clipboard_offer(_ handle: UnsafeMutableRawPointer?, _ text: UnsafePointer<CChar>) -> Int32
@_silgen_name("ss_clipboard_take")
func ss_clipboard_take(_ handle: UnsafeMutableRawPointer?) -> UnsafeMutablePointer<CChar>?
@_silgen_name("ss_cursor_sender_create")
func ss_cursor_sender_create(_ handle: UnsafeMutableRawPointer?) -> UnsafeMutableRawPointer?
@_silgen_name("ss_cursor_sender_position")
func ss_cursor_sender_position(_ sender: UnsafeMutableRawPointer?, _ x: Int32, _ y: Int32, _ visible: Int32) -> Int32
@_silgen_name("ss_cursor_sender_image")
func ss_cursor_sender_image(
    _ sender: UnsafeMutableRawPointer?, _ width: UInt32, _ height: UInt32, _ hotX: UInt32, _ hotY: UInt32,
    _ bgra: UnsafePointer<UInt8>?, _ length: Int
) -> Int32
@_silgen_name("ss_cursor_sender_free")
func ss_cursor_sender_free(_ sender: UnsafeMutableRawPointer?)
@_silgen_name("ss_video_sender_create")
func ss_video_sender_create(_ handle: UnsafeMutableRawPointer?, _ stream: UInt64) -> UnsafeMutableRawPointer?
@_silgen_name("ss_video_sender_frame")
func ss_video_sender_frame(
    _ sender: UnsafeMutableRawPointer?, _ data: UnsafePointer<UInt8>?, _ length: Int, _ frame: UInt64
) -> Int32
@_silgen_name("ss_video_sender_free")
func ss_video_sender_free(_ sender: UnsafeMutableRawPointer?)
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
    func send(_ data: Data, frame: UInt64) -> Bool {
        data.withUnsafeBytes {
            ss_video_sender_frame(handle, $0.bindMemory(to: UInt8.self).baseAddress, data.count, frame) == 1
        }
    }
    deinit { ss_video_sender_free(handle) }
}
