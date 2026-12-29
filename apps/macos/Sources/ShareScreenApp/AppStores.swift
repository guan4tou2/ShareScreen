import Combine
import Foundation

// AppState coordinates; these stores hold the state each part of the window shows. A view that
// needs one part observes that store alone and is not redrawn when another part changes.
// AppState keeps a same-named property for each value, so the coordinating code reads and
// writes them as before, and still announces every change to views that observe AppState.

/// The connection to the paired computer and what that computer reported.
final class ConnectionStore: ObservableObject {
    @Published var phase = ConnectionPhase.disconnected
    @Published var message = "尚未連線"
    @Published var linkMessage = "首次請手動輸入 Windows 位址並配對"
    @Published var remoteMonitors: [RemoteMonitor] = []
    @Published var peerAppVersion: String?
    /// Peer OS reported in Hello; nil before connecting or for older peers.
    @Published var peerPlatform: String?
    /// What the peer's video receiver decodes; picks the extended-desktop format.
    @Published var peerVideoCaps: PeerVideoCapabilities?
    /// Windows is locked; control resumes on unlock when it was on before.
    @Published var peerLocked = false
    @Published var sessionRoles: SessionRoles?
}

/// The screen arrangement: the blocks being edited and their names.
final class ArrangementStore: ObservableObject {
    @Published var blocks: [AppState.Block] = []
    @Published var displayNames: [String: String] = [:]
    @Published var inlineError: String?
    @Published var demoMode = true
    @Published var savedAtText: String?
    @Published var layoutProposal: String?
}

/// The extended desktop: its phase, chosen screen and quality.
final class StreamStore: ObservableObject {
    @Published var phase = VideoPhase.off
    @Published var message = WorkspaceUI.windowsMode
    @Published var profile = StreamProfile()
    @Published var receiverMonitor = ""
    @Published var supported = false
}

/// Finding and pairing devices, and the devices already paired.
final class PairingStore: ObservableObject {
    @Published var code = ""
    @Published var phase = PairingPhase.idle
    @Published var message = "在 Windows 顯示一次性配對碼，再於這裡輸入。只需配對一次。"
    @Published var discovered: [DiscoveredWindows] = []
    @Published var discoveryMessage = "可尋找區網中的 Mac 或 Windows；廣播資料仍需配對驗證"
    @Published var deviceProfiles: [String: DeviceProfile] = [:]
}

extension AppState {
    /// Announces each store's change to the views that still observe AppState as a whole.
    func forwardStoreChanges() -> [AnyCancellable] {
        let stores: [ObservableObjectPublisher] = [
            connection.objectWillChange, arrangement.objectWillChange, stream.objectWillChange,
            pairingStore.objectWillChange,
        ]
        return stores.map { $0.sink { [weak self] in self?.objectWillChange.send() } }
    }

    var connectionState: ConnectionPhase {
        get { connection.phase }
        set { connection.phase = newValue }
    }
    var connectionMessage: String {
        get { connection.message }
        set { connection.message = newValue }
    }
    var linkMessage: String {
        get { connection.linkMessage }
        set { connection.linkMessage = newValue }
    }
    var remoteMonitors: [RemoteMonitor] {
        get { connection.remoteMonitors }
        set { connection.remoteMonitors = newValue }
    }
    var peerAppVersion: String? {
        get { connection.peerAppVersion }
        set { connection.peerAppVersion = newValue }
    }
    var peerPlatform: String? {
        get { connection.peerPlatform }
        set { connection.peerPlatform = newValue }
    }
    var peerVideoCaps: PeerVideoCapabilities? {
        get { connection.peerVideoCaps }
        set { connection.peerVideoCaps = newValue }
    }
    var peerLocked: Bool {
        get { connection.peerLocked }
        set { connection.peerLocked = newValue }
    }
    var sessionRoles: SessionRoles? {
        get { connection.sessionRoles }
        set { connection.sessionRoles = newValue }
    }

    var blocks: [Block] {
        get { arrangement.blocks }
        set { arrangement.blocks = newValue }
    }
    var displayNames: [String: String] {
        get { arrangement.displayNames }
        set { arrangement.displayNames = newValue }
    }
    var inlineError: String? {
        get { arrangement.inlineError }
        set { arrangement.inlineError = newValue }
    }
    var demoMode: Bool {
        get { arrangement.demoMode }
        set { arrangement.demoMode = newValue }
    }
    var savedAtText: String? {
        get { arrangement.savedAtText }
        set { arrangement.savedAtText = newValue }
    }
    var layoutProposal: String? {
        get { arrangement.layoutProposal }
        set { arrangement.layoutProposal = newValue }
    }

    var videoPhase: VideoPhase {
        get { stream.phase }
        set { stream.phase = newValue }
    }
    var videoMessage: String {
        get { stream.message }
        set { stream.message = newValue }
    }
    var streamProfile: StreamProfile {
        get { stream.profile }
        set { stream.profile = newValue }
    }
    var receiverMonitor: String {
        get { stream.receiverMonitor }
        set { stream.receiverMonitor = newValue }
    }
    var videoSupported: Bool {
        get { stream.supported }
        set { stream.supported = newValue }
    }

    var pairingCode: String {
        get { pairingStore.code }
        set { pairingStore.code = newValue }
    }
    var pairingPhase: PairingPhase {
        get { pairingStore.phase }
        set { pairingStore.phase = newValue }
    }
    var pairingMessage: String {
        get { pairingStore.message }
        set { pairingStore.message = newValue }
    }
    var discoveredWindows: [DiscoveredWindows] {
        get { pairingStore.discovered }
        set { pairingStore.discovered = newValue }
    }
    var discoveryMessage: String {
        get { pairingStore.discoveryMessage }
        set { pairingStore.discoveryMessage = newValue }
    }
    var deviceProfiles: [String: DeviceProfile] {
        get { pairingStore.deviceProfiles }
        set { pairingStore.deviceProfiles = newValue }
    }
}
