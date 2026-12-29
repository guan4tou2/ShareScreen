import ShareScreenFFI
import SwiftUI

struct StreamProfile: Codable, Equatable {
    static var release: String { String(cString: ss_stream_release()) }
    var height = 1080
    var fps = 30
    var hevc = false
    var adaptive = true
    // nil migrates existing preferences to auto. Runtime profiles are always explicit.
    var inter: Bool?
    /// The one format a macOS receiver decodes: 1080p30 H.264 with inter frames.
    static let macReceiver = Self(height: 1080, fps: 30, hevc: false, adaptive: true, inter: true)

    /// Formats to try in order, best first, each fitted to what the receiver declared. Empty
    /// when the receiver declared nothing (not connected, or no video receiver).
    func candidates(receiver: PeerVideoCapabilities?) -> [Self] {
        guard let receiver else { return [] }
        var result: [Self] = []
        for profile in preferred() {
            if let fitted = receiver.fitted(profile), !result.contains(fitted) { result.append(fitted) }
        }
        return result
    }
    /// The formats this choice allows, best first: HEVC, then H.264, then independent frames.
    private func preferred() -> [Self] {
        var independent = self
        independent.inter = false
        independent.hevc = false
        guard inter != false else { return [independent] }
        var avc = self
        avc.inter = true
        avc.hevc = false
        var high = avc
        high.hevc = true
        return hevc || inter == nil ? [high, avc, independent] : [avc, independent]
    }
    static let responsive = Self(height: 1080, fps: 60, hevc: false, adaptive: true)
    var normalized: Self {
        [1080, 1440, 2160].contains(height) && [30, 60].contains(fps) ? self : Self()
    }
    var width: Int { height * 16 / 9 }
    /// Frames between forced key frames. Ordered (low-latency) streams run over TCP and lose no
    /// frames, so a key frame is needed only when a receiver resets its decoder. A receiver
    /// that asks for one then (Windows, after its GPU-to-software fallback) gets a key frame
    /// every 20 s as a safety net: each one is a burst of several times the usual frame size.
    /// A receiver that cannot ask keeps the 2 s interval, which bounds a freeze to 2 s.
    var keyFrameInterval: Int { keyFrameInterval(receiverAsks: false) }
    func keyFrameInterval(receiverAsks: Bool) -> Int { inter == true ? fps * (receiverAsks ? 20 : 2) : 1 }
    /// Over Wi-Fi the extended desktop is limited to 1080p: 1440p and 4K need 26 to 216 Mbps,
    /// more than a shared Wi-Fi link holds steadily.
    func limited(wireless: Bool) -> Self {
        guard wireless, height > 1080 else { return self }
        var profile = self
        profile.height = 1080
        return profile
    }
    var label: String { "\(height)p，\(fps) fps，\(hevc ? "HEVC" : "H.264")，\(inter == true ? "低延遲" : "獨立幀")" }
    var bitrate: Int {
        if inter == true {
            let mbps = height == 2160 ? 48 : height == 1440 ? 26 : 16
            return mbps * (fps == 60 ? 10 : 7) * (hevc ? 75_000 : 100_000)
        }
        let base = height == 2160 ? 144 : height == 1440 ? 80 : 48
        return base * (fps == 60 ? 15 : 10) * (hevc ? 75_000 : 100_000)
    }
}

/// What the peer's video receiver decodes, from its Capabilities (0.15) or, for older peers,
/// derived by the session from its release. Field names follow the session's JSON.
struct PeerVideoCapabilities: Codable, Equatable {
    var codecs: [String] = []
    var max_width = 0
    var max_height = 0
    var max_fps = 0
    var color_ranges: [String] = []

    static func codec(_ profile: StreamProfile) -> String {
        profile.inter == true ? (profile.hevc ? "hevc_inter" : "h264_inter") : "h264_intra"
    }
    func allows(_ profile: StreamProfile) -> Bool {
        codecs.contains(Self.codec(profile)) && profile.width <= max_width && profile.height <= max_height
            && profile.fps <= max_fps
    }
    /// The profile itself when allowed; otherwise the same format at the largest size and rate
    /// the receiver takes; nil when it does not take the format at all.
    func fitted(_ profile: StreamProfile) -> StreamProfile? {
        if allows(profile) { return profile }
        var smaller = profile
        guard
            let height = [2160, 1440, 1080].first(where: {
                $0 <= profile.height && $0 <= max_height && $0 * 16 / 9 <= max_width
            }),
            let fps = [60, 30].first(where: { $0 <= profile.fps && $0 <= max_fps })
        else { return nil }
        smaller.height = height
        smaller.fps = fps
        return allows(smaller) ? smaller : nil
    }
}

struct RateControl {
    private var bad = 0, good = 0
    mutating func target(
        base: Int, current: Int, rtt: Double?, sent: Double, dropped: Double,
        writtenFPS: Double? = nil, writeMS: Double? = nil, frameMS: Double = 1000.0 / 30,
        queueMS: Double? = nil
    ) -> Int {
        guard sent + dropped >= 5 else {
            bad = 0
            good = 0
            return current
        }
        let loss = dropped / (sent + dropped)
        // The latest-frame slot can overwrite encoded frames even at low control RTT.
        // Ignore sparse updates and tolerate skew between the two sampling windows.
        let delivery =
            writtenFPS.flatMap { fps in
                sent >= 15 && fps.isFinite && fps >= 0 ? fps / sent : nil
            } ?? 1
        // Writes that block for half a frame mean the socket buffer is full: the link is
        // slower than the bitrate. This shows before frames are lost or RTT climbs.
        let write = writeMS ?? 0
        // Queueing delay measured from the receiver's arrival times: frames waiting in buffers
        // or Wi-Fi retries. 30 ms is about two frames at 60 fps and is felt as lag.
        let queue = queueMS ?? 0
        bad =
            delivery < 0.75 || loss > 0.12 || (rtt ?? 0) > 80 || write > frameMS / 2 || queue > 30 ? bad + 1 : 0
        good =
            delivery >= 0.90 && loss < 0.025 && (rtt ?? 0) < 40 && write < frameMS / 4 && queue < 10
            ? good + 1 : 0
        if bad >= 3 {
            bad = 0
            return max(base / 4, current * 3 / 4)
        }
        if good >= 8 {
            good = 0
            return min(base, current + base / 10)
        }
        return current
    }
}

struct QualitySettings: View {
    let app: AppState
    /// Only the stream: the rest of the app does not redraw these controls.
    @ObservedObject var stream: StreamStore
    init(app: AppState) {
        self.app = app
        stream = app.stream
    }
    var body: some View {
        VStack(alignment: .leading, spacing: 10) {
            Text("延伸畫質").font(.headline)
            VStack(alignment: .leading, spacing: 10) {
                Picker("解析度", selection: $stream.profile.height) {
                    Text("1080p").tag(1080)
                    Text("1440p").tag(1440)
                    Text("4K").tag(2160)
                }.pickerStyle(.segmented)
                Picker("更新率", selection: $stream.profile.fps) {
                    Text("30 fps").tag(30)
                    Text("60 fps").tag(60)
                }.pickerStyle(.segmented)
                Picker(
                    "編碼方式",
                    selection: Binding(
                        get: {
                            stream.profile.inter == false
                                ? 2 : stream.profile.inter == true && !stream.profile.hevc ? 1 : 0
                        },
                        set: { choice in
                            stream.profile.hevc = choice == 0
                            stream.profile.inter = choice != 2
                        })
                ) {
                    Text("自動，優先 HEVC").tag(0)
                    Text("H.264 低延遲").tag(1)
                    Text("H.264 獨立幀").tag(2)
                }
                Toggle("依延遲與丟幀調整位元率", isOn: $stream.profile.adaptive)
                Hint("只會使用對方能接收的格式。自動模式會在 HEVC 無法啟動時改用 H.264。")
                HStack {
                    Button("流暢捲動，1080p 60 fps") { stream.profile = .responsive }
                    Button("使用獨立幀") { stream.profile = StreamProfile(inter: false) }
                }
                Hint("有線連線捲動或拖曳不順時，可先試 60 fps。若 Windows 顯示幀率跟不上，請改回 30 fps。")
            }.padding(8)
        }.disabled(!stream.phase.isIdle).onChange(of: stream.profile) { _ in
            app.saveConnectionSettings()
        }
    }
}
