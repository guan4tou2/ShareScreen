import Darwin
import Foundation
import ShareScreenFFI

struct DiscoveredWindows: Identifiable, Equatable {
    let id: String
    let name: String
    let fingerprint: String
    let addresses: [String]
    /// Unverified TXT hint ("macos" / "windows"); the TLS Hello is authoritative.
    var platform: String? = nil
    func preferredAddresses(local: NetworkInventory) -> [String] {
        // A Bridge is a distinct OS type, not proof of Thunderbolt. Its active
        // IPv4 link-local address still provides a direct-link candidate.
        let directLinkReady = local.adapters.contains { adapter in
            adapter.up && ["ethernet", "thunderbolt", "bridge"].contains(adapter.kind)
                && adapter.addresses.contains {
                    $0.hasPrefix("169.254.") && NetworkEndpoint($0 + ":1")?.ipv4 == true
                }
        }
        func priority(_ address: String) -> Int {
            guard directLinkReady, let endpoint = NetworkEndpoint(address), endpoint.ipv4,
                endpoint.host.hasPrefix("169.254.")
            else { return 1 }
            return 0
        }
        return addresses.enumerated().sorted {
            let a = priority($0.element)
            let b = priority($1.element)
            return a == b ? $0.offset < $1.offset : a < b
        }.map(\.element)
    }
    func preferredAddress(local: NetworkInventory) -> String? { preferredAddresses(local: local).first }
    static func from(name: String, txt: Data?, addresses: [Data]) -> DiscoveredWindows? {
        let record = txt.map(NetService.dictionary(fromTXTRecord:)) ?? [:]
        guard let value = record["fp"],
            let fingerprint = String(data: value, encoding: .utf8), fingerprint.count == 64,
            fingerprint.allSatisfy({ "0123456789abcdefABCDEF".contains($0) })
        else { return nil }
        let endpoints = addresses.prefix(8).compactMap { data -> String? in
            data.withUnsafeBytes { bytes in
                guard let base = bytes.baseAddress, data.count >= MemoryLayout<sockaddr_in>.size else { return nil }
                let socket = base.loadUnaligned(as: sockaddr_in.self)
                guard socket.sin_family == AF_INET else { return nil }
                var ip = socket.sin_addr
                var chars = [CChar](repeating: 0, count: Int(INET_ADDRSTRLEN))
                guard inet_ntop(AF_INET, &ip, &chars, socklen_t(chars.count)) != nil else { return nil }
                let port = UInt16(bigEndian: socket.sin_port)
                guard port > 0 else { return nil }
                return "\(String(cString:chars)):\(port)"
            }
        }
        guard !endpoints.isEmpty else { return nil }
        let os = record["os"].flatMap { String(data: $0, encoding: .utf8) }
        return DiscoveredWindows(
            id: name, name: name, fingerprint: fingerprint.lowercased(), addresses: Array(Set(endpoints)).sorted(),
            platform: ["macos", "windows"].contains(os ?? "") ? os : nil)
    }
}
/// Browser runs only after an explicit user request or previously enabled automatic routing.
final class DeviceDiscovery: NSObject, NetServiceBrowserDelegate, NetServiceDelegate {
    private let browser = NetServiceBrowser()
    private var services: [String: NetService] = [:]
    private var timer: Timer?
    private var resolving = Set<String>()
    private var monitoring = Set<String>()
    private var devices: [String: DiscoveredWindows] = [:]
    var onChange: (([DiscoveredWindows]) -> Void)?
    var onError: ((String) -> Void)?
    private(set) var running = false
    override init() {
        super.init()
        browser.delegate = self
    }
    func start() {
        guard !running else { return }
        running = true
        browser.searchForServices(ofType: "_sharescreen._tcp.", inDomain: "local.")
        let timer = Timer(timeInterval: 5, repeats: true) { [weak self] _ in
            guard let self else { return }
            for service in self.services.values where !self.resolving.contains(service.name) {
                self.resolving.insert(service.name)
                service.resolve(withTimeout: 5)
            }
        }
        RunLoop.main.add(timer, forMode: .common)
        self.timer = timer
    }
    func stop() {
        timer?.invalidate()
        timer = nil
        browser.stop()
        resolving = []
        monitoring = []
        for service in services.values {
            service.stop()
            service.stopMonitoring()
            service.delegate = nil
        }
        services = [:]
        devices = [:]
        running = false
        publish()
    }
    private func publish() { onChange?(devices.values.sorted { $0.name < $1.name }) }
    func netServiceBrowser(_ browser: NetServiceBrowser, didFind service: NetService, moreComing: Bool) {
        guard (services.count < 16 || services[service.name] != nil), service.name.utf8.count <= 255 else { return }
        services[service.name] = service
        service.delegate = self
        resolving.insert(service.name)
        service.resolve(withTimeout: 5)
    }
    func netServiceBrowser(_ browser: NetServiceBrowser, didRemove service: NetService, moreComing: Bool) {
        if let removed = services.removeValue(forKey: service.name) {
            removed.stop()
            removed.stopMonitoring()
            removed.delegate = nil
        }
        devices.removeValue(forKey: service.name)
        resolving.remove(service.name)
        monitoring.remove(service.name)
        publish()
    }
    func netServiceBrowser(_ browser: NetServiceBrowser, didNotSearch errorDict: [String: NSNumber]) {
        running = false
        timer?.invalidate()
        timer = nil
        onError?("無法探索區域網路。請確認系統的區域網路權限；仍可手動輸入 IP。")
    }
    func netServiceDidResolveAddress(_ service: NetService) {
        guard services[service.name] === service else { return }
        resolving.remove(service.name)
        update(service)
        if !monitoring.contains(service.name) {
            monitoring.insert(service.name)
            service.startMonitoring()
        }
    }
    func netService(_ sender: NetService, didUpdateTXTRecord data: Data) {
        guard services[sender.name] === sender else { return }
        update(sender)
    }
    func netService(_ sender: NetService, didNotResolve errorDict: [String: NSNumber]) {
        guard services[sender.name] === sender else { return }
        resolving.remove(sender.name)
        devices.removeValue(forKey: sender.name)
        publish()
    }
    private func update(_ service: NetService) {
        if let device = DiscoveredWindows.from(
            name: service.name, txt: service.txtRecordData(), addresses: service.addresses ?? [])
        {
            devices[service.name] = device
            publish()
        }
    }
}
