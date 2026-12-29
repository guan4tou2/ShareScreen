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
    /// The picture's pixel size when it follows the receiving screen's shape (0.15). Nil keeps
    /// 16:9 at `height`, which stays the quality tier the person chose.
    var frame: Frame?
    /// The picture uses 0–255 instead of 16–235. Only for a receiver that declared `full`.
    var fullRange: Bool?
    /// Retina-style virtual display: the Mac sees half the pixels as points, so text keeps its
    /// usual size on a 1440p or 4K receiver. A saved preference; applies from 1440p.
    var hiDPI: Bool?
    /// Sharp text: HEVC 4:4:4 keeps full color detail around text. A saved preference; used
    /// over a wired link with a receiver that declared `hevc_444` (0.15).
    var sharpText: Bool?
    /// This stream is HEVC 4:4:4. Decided per stream, never saved.
    var chroma444: Bool?
    struct Frame: Codable, Equatable {
        var width: Int
        var height: Int
    }
    /// The one format a macOS receiver decodes: 1080p30 H.264 with inter frames.
    static let macReceiver = Self(height: 1080, fps: 30, hevc: false, adaptive: true, inter: true)

    /// Formats to try in order, best first, each fitted to what the receiver declared. Empty
    /// when the receiver declared nothing (not connected, or no video receiver).
    /// `screen` is the receiving screen in pixels: a receiver that takes any size gets a picture
    /// of the same shape instead of 16:9 with black bars.
    func candidates(receiver: PeerVideoCapabilities?, screen: CGSize? = nil, wired: Bool = false) -> [Self] {
        guard let receiver else { return [] }
        var result: [Self] = []
        var formats = preferred()
        // Sharp text first; the same picture in 4:2:0 follows if the encoder or receiver refuses.
        if sharpText == true, wired, let first = formats.first, first.hevc, first.inter == true {
            var sharp = first
            sharp.chroma444 = true
            formats.insert(sharp, at: 0)
        }
        for profile in formats {
            guard var fitted = receiver.fitted(profile) else { continue }
            if let screen, receiver.any_aspect == true, let shaped = fitted.shaped(to: screen),
                receiver.allows(shaped)
            {
                fitted = shaped
            }
            if receiver.color_ranges.contains("full") { fitted.fullRange = true }
            if !result.contains(fitted) { result.append(fitted) }
        }
        return result
    }
    /// This tier with the screen's shape: the screen's own size when it has at most 1.4 times the
    /// tier's 16:9 pixels, otherwise scaled down to the tier's pixel count. Width rounds down to
    /// 16 and height to 8 (what decoders and receivers take). Nil for a 16:9 screen or one too
    /// small or odd to use.
    func shaped(to screen: CGSize) -> Self? {
        let tierWidth = Double(height * 16 / 9)
        let tierHeight = Double(height)
        let w = Double(screen.width)
        let h = Double(screen.height)
        guard w >= 480, h >= 480, w.isFinite, h.isFinite, abs(w / h - 16.0 / 9.0) > 0.01 else { return nil }
        let scale = w * h <= tierWidth * tierHeight * 1.4 ? 1 : (tierWidth * tierHeight / (w * h)).squareRoot()
        var width = Int(w * scale) / 16 * 16
        var pictureHeight = Int(h * scale) / 8 * 8
        // Keep inside 4096 and 4K's pixel count, the receivers' limits.
        while width > 4096 || pictureHeight > 4096 || width * pictureHeight > 3840 * 2160 {
            width = Int(Double(width) * 0.98) / 16 * 16
            pictureHeight = Int(Double(pictureHeight) * 0.98) / 8 * 8
        }
        guard width >= 480, pictureHeight >= 480 else { return nil }
        var profile = self
        profile.frame = Frame(width: width, height: pictureHeight)
        return profile
    }
    /// The formats this choice allows, best first: HEVC, then H.264, then independent frames as
    /// the automatic fallback. Independent frames are no longer a choice of their own; a saved
    /// `inter == false` from 0.14 counts as automatic.
    private func preferred() -> [Self] {
        var independent = self
        independent.inter = false
        independent.hevc = false
        var avc = self
        avc.inter = true
        avc.hevc = false
        var high = avc
        high.hevc = true
        return hevc || inter != true ? [high, avc, independent] : [avc, independent]
    }
    static let responsive = Self(height: 1080, fps: 60, hevc: false, adaptive: true)
    /// The saved choice: a known tier and rate. Shape and color range are decided per stream.
    var normalized: Self {
        guard [1080, 1440, 2160].contains(height) && [30, 60].contains(fps) else { return Self() }
        var profile = self
        profile.frame = nil
        profile.fullRange = nil
        profile.chroma444 = nil
        return profile
    }
    /// Pixel size of the picture; `height` alone is the tier.
    var width: Int { frame?.width ?? height * 16 / 9 }
    var pixelHeight: Int { frame?.height ?? height }
    /// HiDPI applies from 1440p; below that half the pixels would be too few points to work in.
    var usesHiDPI: Bool { hiDPI == true && height >= 1440 }
    /// The virtual display's size in points.
    var points: CGSize {
        usesHiDPI ? CGSize(width: width / 2, height: pixelHeight / 2) : CGSize(width: width, height: pixelHeight)
    }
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
        profile.frame = nil
        return profile
    }
    var label: String {
        "\(frame.map { "\($0.width)×\($0.height)" } ?? "\(height)p")，\(fps) fps，\(hevc ? (chroma444 == true ? "HEVC 4:4:4" : "HEVC") : "H.264")，\(inter == true ? "低延遲" : "獨立幀")"
    }
    /// The saved choice in words: the format is decided per stream, HEVC first unless H.264 was
    /// chosen, so a saved 0.14 `inter == false` must not read as independent frames.
    var choiceLabel: String {
        "\(height)p，\(fps) fps，\(hevc || inter != true ? "優先 HEVC" : "H.264")"
    }
    var bitrate: Int {
        if inter == true {
            let mbps = height == 2160 ? 48 : height == 1440 ? 26 : 16
            // 4:4:4 carries twice the chroma samples of 4:2:0; a quarter more keeps text edges clean.
            return mbps * (fps == 60 ? 10 : 7) * (hevc ? 75_000 : 100_000) * (chroma444 == true ? 5 : 4) / 4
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
    /// Takes any size inside the limits, not only the three 16:9 ones (0.15).
    var any_aspect: Bool? = nil

    static func standardSize(_ width: Int, _ height: Int) -> Bool {
        [(1920, 1080), (2560, 1440), (3840, 2160)].contains { $0 == (width, height) }
    }
    /// Same rule as the session's `free_size`.
    static func freeSize(_ width: Int, _ height: Int) -> Bool {
        (480...4096).contains(width) && (480...4096).contains(height) && width % 16 == 0 && height % 8 == 0
            && width * height <= 3840 * 2160
    }
    static func codec(_ profile: StreamProfile) -> String {
        profile.inter == true
            ? (profile.hevc ? (profile.chroma444 == true ? "hevc_444" : "hevc_inter") : "h264_inter") : "h264_intra"
    }
    func allows(_ profile: StreamProfile) -> Bool {
        codecs.contains(Self.codec(profile)) && profile.width <= max_width && profile.pixelHeight <= max_height
            && profile.fps <= max_fps
            && (Self.standardSize(profile.width, profile.pixelHeight)
                || any_aspect == true && Self.freeSize(profile.width, profile.pixelHeight))
    }
    /// The profile itself when allowed; otherwise the same format at the largest size and rate
    /// the receiver takes; nil when it does not take the format at all.
    func fitted(_ profile: StreamProfile) -> StreamProfile? {
        if allows(profile) { return profile }
        var smaller = profile
        smaller.frame = nil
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

/// Picks the encoder's bit rate from samples taken every half second (0.15; was every second).
/// Two bad samples in a row (one second) cut it by a quarter. A queueing delay that keeps
/// rising cuts a fifth before it gets bad, at most once every two seconds. Eight good samples in
/// a row (four seconds) add a tenth of the base, so recovery climbs in steps and never swings.
struct RateControl {
    private var bad = 0, good = 0
    /// The last queueing delays, oldest first.
    private var queues: [Double] = []
    /// Samples until the trend may cut again.
    private var hold = 0
    /// Samples a trend cut waits before the next one.
    static let trendHold = 4
    mutating func target(
        base: Int, current: Int, rtt: Double?, sent: Double, dropped: Double,
        writtenFPS: Double? = nil, writeMS: Double? = nil, frameMS: Double = 1000.0 / 30,
        queueMS: Double? = nil
    ) -> Int {
        guard sent + dropped >= 5 else {
            bad = 0
            good = 0
            queues = []
            return current
        }
        if hold > 0 { hold -= 1 }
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
        let queue = queueMS.flatMap { $0.isFinite && $0 >= 0 ? $0 : nil }
        if let queue {
            queues.append(queue)
            if queues.count > 3 { queues.removeFirst() }
        }
        bad =
            delivery < 0.75 || loss > 0.12 || (rtt ?? 0) > 80 || write > frameMS / 2 || (queue ?? 0) > 30
            ? bad + 1 : 0
        good =
            delivery >= 0.90 && loss < 0.025 && (rtt ?? 0) < 40 && write < frameMS / 4 && (queue ?? 0) < 10
            ? good + 1 : 0
        if bad >= 2 {
            bad = 0
            good = 0
            hold = Self.trendHold
            return max(base / 4, current * 3 / 4)
        }
        if hold == 0 && Self.rising(queues) {
            good = 0
            hold = Self.trendHold
            queues = []
            return max(base / 4, current * 4 / 5)
        }
        if good >= 8 {
            good = 0
            return min(base, current + base / 10)
        }
        return current
    }
    /// Three samples, each more than 3 ms above the one before, ending above 12 ms: buffers are
    /// filling. Below 12 ms the steps are noise.
    static func rising(_ queues: [Double]) -> Bool {
        queues.count >= 3 && queues.last! > 12 && zip(queues, queues.dropFirst()).allSatisfy { $1 > $0 + 3 }
    }
}

/// Three plain choices for the extended desktop (0.15); the details stay in the advanced group.
enum QualityPreset: String, CaseIterable, Identifiable {
    case balanced, smooth, sharp
    var id: String { rawValue }
    var title: String {
        switch self {
        case .balanced: return "平衡 1080p30"
        case .smooth: return "流暢 1080p60"
        case .sharp: return "銳利 1440p"
        }
    }
    var size: (height: Int, fps: Int) {
        switch self {
        case .balanced: return (1080, 30)
        case .smooth: return (1080, 60)
        case .sharp: return (1440, 30)
        }
    }
    func applied(to profile: StreamProfile) -> StreamProfile {
        var next = profile
        next.height = size.height
        next.fps = size.fps
        next.hiDPI = self == .sharp ? true : nil
        return next
    }
    static func matching(_ profile: StreamProfile) -> Self? {
        allCases.first { $0.size == (profile.height, profile.fps) }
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
            Picker(
                "情境",
                selection: Binding(
                    get: { QualityPreset.matching(stream.profile) },
                    set: { preset in if let preset { stream.profile = preset.applied(to: stream.profile) } })
            ) {
                ForEach(QualityPreset.allCases) { Text($0.title).tag(Optional($0)) }
                if QualityPreset.matching(stream.profile) == nil { Text("自訂").tag(QualityPreset?.none) }
            }.pickerStyle(.segmented)
            DisclosureGroup("進階影像選項") {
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
                            get: { stream.profile.inter == true && !stream.profile.hevc ? 1 : 0 },
                            set: { choice in
                                stream.profile.hevc = choice == 0
                                stream.profile.inter = true
                            })
                    ) {
                        Text("自動，優先 HEVC").tag(0)
                        Text("H.264 低延遲").tag(1)
                    }
                    Toggle(
                        "HiDPI 文字",
                        isOn: Binding(
                            get: { stream.profile.hiDPI == true }, set: { stream.profile.hiDPI = $0 ? true : nil })
                    ).disabled(stream.profile.height < 1440)
                    Hint("1440p 與 4K 可用，文字維持一般大小。")
                    Toggle(
                        "文字銳利（HEVC 4:4:4）",
                        isOn: Binding(
                            get: { stream.profile.sharpText == true },
                            set: { stream.profile.sharpText = $0 ? true : nil })
                    ).disabled(stream.profile.inter == true && !stream.profile.hevc)
                    Hint("有線連線且對方支援時使用，位元率約多四分之一；不支援時自動改用一般 HEVC。")
                    Toggle("依延遲與丟幀調整位元率", isOn: $stream.profile.adaptive)
                    Hint("只會使用對方能接收的格式。自動模式會在 HEVC 無法啟動時改用 H.264。")
                }.padding(8)
            }.font(.callout)
        }.disabled(!stream.phase.isSettled).onChange(of: stream.profile) { _ in
            app.saveConnectionSettings()
            app.restartStreamIfLive()
        }
    }
}
