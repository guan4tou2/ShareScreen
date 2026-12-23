import Darwin
import Foundation
import ShareScreenFFI
import SystemConfiguration

struct NetworkAdapter: Codable, Equatable, Identifiable {
    let id: String
    let name: String
    let kind: String
    let up: Bool
    let addresses: [String]
    let link_speed_bps: UInt64?
    var typeLabel: String {
        switch kind {
        case "wifi": return "Wi-Fi"
        case "ethernet": return "有線網路"
        case "thunderbolt": return "Thunderbolt"
        case "bridge": return "橋接網路"
        default: return "其他／未確認"
        }
    }
}
struct NetworkInventory: Codable, Equatable {
    let adapters: [NetworkAdapter]
    let listeners: [String]
    let error: String?
    static let empty = NetworkInventory(adapters: [], listeners: [], error: nil)
    /// Wi-Fi is up and no wired adapter has a routable address.
    var onWiFiOnly: Bool {
        let routable = { (a: NetworkAdapter) in
            a.up && a.addresses.contains { !$0.hasPrefix("169.254.") && !$0.hasPrefix("fe80") }
        }
        return adapters.contains { $0.kind == "wifi" && routable($0) }
            && !adapters.contains { ["ethernet", "thunderbolt"].contains($0.kind) && routable($0) }
    }
    /// A wired or bridge adapter is up with an IPv4 link-local address: a cable straight to the
    /// other computer. A bridge alone is not proof of Thunderbolt, but its link-local address is a
    /// direct link. A pulled cable takes that address away.
    var directLinkReady: Bool {
        adapters.contains { adapter in
            adapter.up && ["ethernet", "thunderbolt", "bridge"].contains(adapter.kind)
                && adapter.addresses.contains { $0.hasPrefix("169.254.") && NetworkEndpoint($0 + ":1")?.ipv4 == true }
        }
    }
    /// The local end of a connection sits on a wired adapter, or on a bridge's IPv4 link-local address.
    func wiredEndpoint(_ endpoint: String?) -> Bool {
        guard let adapter = adapter(endpoint: endpoint), adapter.up else { return false }
        if ["ethernet", "thunderbolt"].contains(adapter.kind) { return true }
        return adapter.kind == "bridge" && NetworkEndpoint(endpoint ?? "")?.host.hasPrefix("169.254.") == true
    }
    /// A hint for ordering, never a filter: the address is link-local with a direct link ready, or
    /// in the same /24 as an IPv4 address of an adapter here that is up. Masks are not known, so a
    /// wider network still gets tried, only later. Virtual adapters on the other computer (Hyper-V,
    /// VMware) advertise addresses this Mac cannot reach; trying them first cost about 20 seconds.
    func likelyReachable(_ address: String) -> Bool {
        guard let endpoint = NetworkEndpoint(address), endpoint.ipv4 else { return false }
        if endpoint.host.hasPrefix("169.254.") { return directLinkReady }
        let prefix = endpoint.host.split(separator: ".").prefix(3)
        return adapters.contains { adapter in
            adapter.up
                && adapter.addresses.contains {
                    NetworkEndpoint($0 + ":1")?.ipv4 == true && !$0.hasPrefix("169.254.")
                        && $0.split(separator: ".").prefix(3) == prefix
                }
        }
    }
    func adapter(endpoint: String?) -> NetworkAdapter? {
        guard let endpoint, let host = NetworkEndpoint(endpoint)?.host else { return nil }
        let matches = adapters.filter { a in
            a.addresses.contains { NetworkEndpoint.normalizedHost($0) == NetworkEndpoint.normalizedHost(host) }
        }
        return matches.count == 1 ? matches[0] : nil
    }
}
struct ReceiverPerformance: Decodable {
    let stream_id: UInt64
    let received_fps_milli: UInt32
    let painted_fps_milli: UInt32
    let decode_us: UInt32
    let convert_us: UInt32
    let paint_us: UInt32
    let width: UInt32
    let height: UInt32
    let overwritten_fps_milli: UInt32
    /// Cursor overlay measurements; absent from receivers before 0.8.2.
    var cursor_received_hz_milli: UInt32? = nil
    var cursor_painted_hz_milli: UInt32? = nil
    var cursor_latency_us: UInt32? = nil
    var cursor_latency_max_us: UInt32? = nil
    var gpu_presenting: Bool? = nil
}
struct NetworkSnapshot: Decodable {
    let supported: Bool
    let local_endpoint: String?
    let peer_endpoint: String?
    let rtt_ms: Double?
    let rtt_age_ms: UInt64?
    let remote: NetworkInventory?
    let report_age_ms: UInt64?
    let video_mbps: Double?
    var video_written_fps: Double? = nil
    /// Average time the session took to write one video frame to the socket.
    var video_write_ms: Double? = nil
    /// Median time recent video frames spent queued on the way to the other computer.
    var video_queue_ms: Double? = nil
    var receiver: ReceiverPerformance? = nil
    var input: PointerPerformance? = nil
}
struct PointerPerformance: Decodable {
    let samples: UInt32, mean_us: UInt32, max_us: UInt32
}
struct NetworkEndpoint: Equatable {
    let host: String
    let port: UInt16
    init?(_ text: String) {
        let host: String
        let portText: String
        if text.hasPrefix("["), let close = text.firstIndex(of: "]"), text.index(after: close) < text.endIndex,
            text[text.index(after: close)] == ":"
        {
            host = String(text[text.index(after: text.startIndex)..<close])
            portText = String(text[text.index(close, offsetBy: 2)...])
        } else {
            let parts = text.split(separator: ":", omittingEmptySubsequences: false)
            guard parts.count == 2 else { return nil }
            host = String(parts[0])
            portText = String(parts[1])
        }
        var v4 = in_addr()
        var v6 = in6_addr()
        let bare = Self.normalizedHost(host)
        guard
            bare.withCString({ inet_pton(AF_INET, $0, &v4) }) == 1
                || bare.withCString({ inet_pton(AF_INET6, $0, &v6) }) == 1,
            let port = UInt16(portText), port > 0
        else { return nil }
        self.host = host
        self.port = port
    }
    static func normalizedHost(_ host: String) -> String {
        host.split(separator: "%", maxSplits: 1).first.map(String.init) ?? host
    }
    var ipv4: Bool {
        var v = in_addr()
        return host.withCString { inet_pton(AF_INET, $0, &v) } == 1
    }
}
struct LinkCandidate: Equatable, Identifiable {
    let address: String
    let adapter: NetworkAdapter
    var id: String { address }
    var priority: Int {
        switch adapter.kind {
        case "thunderbolt", "ethernet": return 0
        case "wifi": return 1
        default: return 2
        }
    }
    static func available(_ report: NetworkInventory) -> [LinkCandidate] {
        // IPv6 scope IDs are machine-local, so automatic fallback only uses IPv4 in this version.
        report.listeners.compactMap { address in
            guard let endpoint = NetworkEndpoint(address), endpoint.ipv4,
                !endpoint.host.hasPrefix("127."), endpoint.host != "0.0.0.0",
                let adapter = report.adapter(endpoint: address), adapter.up,
                ["wifi", "ethernet", "thunderbolt"].contains(adapter.kind)
            else { return nil }
            return LinkCandidate(address: address, adapter: adapter)
        }.sorted { $0.priority == $1.priority ? $0.address < $1.address : $0.priority < $1.priority }
    }
    func verifiedWired(localEndpoint: String?, inventory: NetworkInventory) -> Bool {
        priority == 0 && inventory.wiredEndpoint(localEndpoint)
    }
}
/// Reads OS interface type and address state. Never scans the LAN or guesses a cable specification.
enum LocalNetworkInventory {
    static func read() -> NetworkInventory {
        var names: [String: (String, String)] = [:]
        if let interfaces = SCNetworkInterfaceCopyAll() as? [SCNetworkInterface] {
            for interface in interfaces {
                guard let bsd = SCNetworkInterfaceGetBSDName(interface) as String? else { continue }
                let type = SCNetworkInterfaceGetInterfaceType(interface) as String?
                let kind =
                    type == (kSCNetworkInterfaceTypeIEEE80211 as String)
                    ? "wifi"
                    : type == (kSCNetworkInterfaceTypeEthernet as String)
                        ? "ethernet" : type == "Thunderbolt" ? "thunderbolt" : type == "Bridge" ? "bridge" : "other"
                names[bsd] = (SCNetworkInterfaceGetLocalizedDisplayName(interface) as String? ?? bsd, kind)
            }
        }
        // Services include configured virtual bridges omitted by physical-interface inventory.
        // User-editable labels never determine transport type.
        if let preferences = SCPreferencesCreate(nil, "ShareScreen read-only diagnostics" as CFString, nil),
            let services = SCNetworkServiceCopyAll(preferences) as? [SCNetworkService]
        {
            for service in services {
                guard let interface = SCNetworkServiceGetInterface(service),
                    let bsd = SCNetworkInterfaceGetBSDName(interface) as String?
                else { continue }
                let type = SCNetworkInterfaceGetInterfaceType(interface) as String?
                let kind =
                    names[bsd]?.1
                    ?? (type == (kSCNetworkInterfaceTypeIEEE80211 as String)
                        ? "wifi" : type == (kSCNetworkInterfaceTypeEthernet as String) ? "ethernet" : "other")
                names[bsd] = (SCNetworkServiceGetName(service) as String? ?? names[bsd]?.0 ?? bsd, kind)
            }
        }
        var first: UnsafeMutablePointer<ifaddrs>?
        guard getifaddrs(&first) == 0, let first else {
            return NetworkInventory(adapters: [], listeners: [], error: "無法讀取本機網路介面")
        }
        defer { freeifaddrs(first) }
        var addresses: [String: Set<String>] = [:]
        var flags: [String: UInt32] = [:]
        var cursor: UnsafeMutablePointer<ifaddrs>? = first
        while let current = cursor {
            let entry = current.pointee
            cursor = entry.ifa_next
            guard let name = entry.ifa_name else { continue }
            let id = String(cString: name)
            guard entry.ifa_flags & UInt32(IFF_LOOPBACK) == 0 else { continue }
            flags[id] = entry.ifa_flags
            guard let addr = entry.ifa_addr, [AF_INET, AF_INET6].contains(Int32(addr.pointee.sa_family)) else {
                continue
            }
            var host = [CChar](repeating: 0, count: Int(NI_MAXHOST))
            if getnameinfo(addr, socklen_t(addr.pointee.sa_len), &host, socklen_t(host.count), nil, 0, NI_NUMERICHOST)
                == 0
            {
                addresses[id, default: []].insert(String(cString: host))
            }
        }
        let adapters = flags.keys.sorted().map { id in
            NetworkAdapter(
                id: id, name: names[id]?.0 ?? id, kind: names[id]?.1 ?? "other",
                up: flags[id, default: 0] & UInt32(IFF_UP | IFF_RUNNING) == UInt32(IFF_UP | IFF_RUNNING),
                addresses: Array(addresses[id, default: []]).sorted(), link_speed_bps: nil)
        }
        return NetworkInventory(adapters: adapters, listeners: [], error: nil)
    }
}

struct ProbeSnapshot: Decodable {
    let state: String
    var ok: Bool? = nil
    var error: String? = nil
    var peer_fingerprint: String? = nil
    var local_endpoint: String? = nil
    var rtt_ms: Double? = nil
    var network: NetworkInventory? = nil
    var address: String? = nil
}
final class LinkProbeBridge {
    private let handle: UnsafeMutableRawPointer
    init(handle: UnsafeMutableRawPointer) { self.handle = handle }
    func status() -> ProbeSnapshot? {
        guard let text = ss_link_probe_status(handle) else { return nil }
        defer { ss_session_string_free(text) }
        return String(cString: text).data(using: .utf8).flatMap {
            try? JSONDecoder().decode(ProbeSnapshot.self, from: $0)
        }
    }
    deinit { ss_link_probe_free(handle) }
}
