import Foundation

@_silgen_name("ss_pairing_client_start")
private func ss_pairing_client_start(
    _ directory: UnsafePointer<CChar>, _ address: UnsafePointer<CChar>, _ code: UnsafePointer<CChar>,
    _ name: UnsafePointer<CChar>
) -> UnsafeMutableRawPointer?
@_silgen_name("ss_pairing_client_status")
private func ss_pairing_client_status(_ client: UnsafeMutableRawPointer) -> UnsafeMutablePointer<CChar>?
@_silgen_name("ss_pairing_client_free")
private func ss_pairing_client_free(_ client: UnsafeMutableRawPointer)

struct PairingSnapshot: Decodable {
    let phase: String
    let message: String
    let peer_fingerprint: String?
}
final class PairingBridge {
    private var handle: UnsafeMutableRawPointer?
    init?(directory: String, address: String, code: String, name: String) {
        handle = directory.withCString { dir in
            address.withCString { addr in
                code.withCString { password in name.withCString { ss_pairing_client_start(dir, addr, password, $0) } }
            }
        }
        if handle == nil { return nil }
    }
    func status() -> PairingSnapshot? {
        guard let handle, let pointer = ss_pairing_client_status(handle) else { return nil }
        defer { ss_session_string_free(pointer) }
        return try? JSONDecoder().decode(PairingSnapshot.self, from: Data(String(cString: pointer).utf8))
    }
    deinit { if let handle { ss_pairing_client_free(handle) } }
    static func endpoints(_ input: String) -> (pair: String, control: String)? {
        let text = input.trimmingCharacters(in: .whitespacesAndNewlines)
        guard let endpoint = NetworkEndpoint(text.contains(":") ? text : "\(text):53001"), endpoint.ipv4 else {
            return nil
        }
        let bytes = endpoint.host.split(separator: ".").compactMap { UInt8($0) }
        guard bytes.count == 4,
            bytes[0] == 10 || bytes[0] == 127 || (bytes[0] == 172 && (16...31).contains(bytes[1]))
                || (bytes[0] == 192 && bytes[1] == 168) || (bytes[0] == 169 && bytes[1] == 254)
        else { return nil }
        return ("\(endpoint.host):53002", "\(endpoint.host):53001")
    }
}
