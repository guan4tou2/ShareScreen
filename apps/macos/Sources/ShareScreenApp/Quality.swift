import SwiftUI

struct StreamProfile: Codable, Equatable {
    var height = 1080
    var fps = 30
    var hevc = false
    var adaptive = true
    var normalized: Self {
        [1080, 1440, 2160].contains(height) && [30, 60].contains(fps) ? self : Self()
    }
    var width: Int { height * 16 / 9 }
    var label: String { "\(height)p · \(fps) fps · \(hevc ? "HEVC" : "H.264")" }
    var bitrate: Int {
        let base = height == 2160 ? 144 : height == 1440 ? 80 : 48
        return base * (fps == 60 ? 15 : 10) * (hevc ? 75_000 : 100_000)
    }
    func compatible(_ peer: String?) -> Bool {
        if height == 1080 && fps == 30 && !hevc { return true }
        guard let version = AppRelease(peer) else { return false }
        guard let minimum = AppRelease("0.13.0") else { return false }
        return version >= minimum
    }
}

struct RateControl {
    private var bad = 0, good = 0
    mutating func target(base: Int, current: Int, rtt: Double?, sent: Double, dropped: Double) -> Int {
        guard sent + dropped >= 5 else {
            bad = 0
            good = 0
            return current
        }
        let loss = dropped / (sent + dropped)
        bad = loss > 0.12 || (rtt ?? 0) > 80 ? bad + 1 : 0
        good = loss < 0.025 && (rtt ?? 0) < 40 ? good + 1 : 0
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
    @ObservedObject var app: AppState
    var body: some View {
        GroupBox("Mac 延伸畫質") {
            VStack(alignment: .leading, spacing: 10) {
                Picker("解析度", selection: $app.streamProfile.height) {
                    Text("1080p").tag(1080)
                    Text("1440p").tag(1440)
                    Text("4K").tag(2160)
                }.pickerStyle(.segmented)
                Picker("更新率", selection: $app.streamProfile.fps) {
                    Text("30 fps").tag(30)
                    Text("60 fps").tag(60)
                }.pickerStyle(.segmented)
                Toggle("使用 HEVC 硬體編碼", isOn: $app.streamProfile.hevc)
                Toggle("依延遲與丟幀調整位元率", isOn: $app.streamProfile.adaptive)
                Hint("初始目標 \(app.streamProfile.bitrate/1_000_000) Mbps。請先停止延伸再調整。高畫質需兩端 0.13 以上，HEVC 需 Windows 解碼器。")
                Button("恢復相容設定") { app.streamProfile = StreamProfile() }
            }.padding(8)
        }.disabled(!["off", "error"].contains(app.videoPhase)).onChange(of: app.streamProfile) { _ in
            app.saveConnectionSettings()
        }
    }
}
