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
@_silgen_name("ss_session_connect")
func ss_session_connect(_ directory: UnsafePointer<CChar>, _ address: UnsafePointer<CChar>) -> UnsafeMutableRawPointer?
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
}
struct SessionSnapshot: Decodable {
    let state: String
    let error: String?
    let peer_fingerprint: String?
    let monitors: [RemoteMonitor]
    var network: NetworkSnapshot? = nil
    var video: VideoSnapshot? = nil
    var video_supported: Bool? = nil
    var peer_app_version: String? = nil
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
    func connect(address: String) {
        disconnect()
        handle = directory.withCString { dir in address.withCString { ss_session_connect(dir, $0) } }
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
    func prepareStream(monitor: String) -> UInt64? {
        guard let handle else { return nil }
        let reply = object(monitor.withCString { string(ss_stream_prepare(handle, $0)) })
        return reply["ok"] as? Bool == true ? (reply["stream_id"] as? NSNumber)?.uint64Value : nil
    }
    func stopStream() { if let handle { _ = string(ss_stream_stop(handle)) } }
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

@_silgen_name("ss_stream_prepare")
func ss_stream_prepare(_ handle: UnsafeMutableRawPointer?, _ monitor: UnsafePointer<CChar>) -> UnsafeMutablePointer<
    CChar
>?
@_silgen_name("ss_stream_stop")
func ss_stream_stop(_ handle: UnsafeMutableRawPointer?) -> UnsafeMutablePointer<CChar>?
@_silgen_name("ss_video_sender_create")
func ss_video_sender_create(_ handle: UnsafeMutableRawPointer?, _ stream: UInt64) -> UnsafeMutableRawPointer?
@_silgen_name("ss_video_sender_frame")
func ss_video_sender_frame(
    _ sender: UnsafeMutableRawPointer?, _ data: UnsafePointer<UInt8>?, _ length: Int, _ frame: UInt64
) -> Int32
@_silgen_name("ss_video_sender_free")
func ss_video_sender_free(_ sender: UnsafeMutableRawPointer?)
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
