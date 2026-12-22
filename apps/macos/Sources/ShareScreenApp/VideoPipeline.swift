import Foundation

/// One line per stage of the extended-desktop video path, Mac capture to Windows display, and
/// the first stage that keeps the stream under the target frame rate.
struct VideoPipeline: Equatable {
    struct Stage: Equatable {
        let name: String
        /// Frames per second leaving this stage; nil when the stage reports no rate.
        let fps: Double?
        /// Average time one frame spends in this stage; nil when the stage reports no time.
        let ms: Double?
    }
    let stages: [Stage]
    let targetFPS: Double

    init(mac: EncodedFrameGate.Snapshot, writtenFPS: Double?, receiver: ReceiverPerformance?, targetFPS: Int) {
        var stages = [
            Stage(name: "擷取", fps: mac.capturedFPS, ms: nil),
            Stage(name: "編碼", fps: mac.sentFPS, ms: mac.averageEncodeMS),
            Stage(name: "交給連線", fps: writtenFPS, ms: mac.averageSendMS),
        ]
        if let receiver {
            stages += [
                Stage(name: "接收", fps: Double(receiver.received_fps_milli) / 1000, ms: nil),
                Stage(name: "解碼", fps: nil, ms: Double(receiver.decode_us) / 1000),
                Stage(name: "轉換", fps: nil, ms: Double(receiver.convert_us) / 1000),
                Stage(name: "呈現", fps: Double(receiver.painted_fps_milli) / 1000, ms: Double(receiver.paint_us) / 1000),
            ]
        }
        self.stages = stages
        self.targetFPS = Double(targetFPS)
    }

    /// The first stage whose frame time exceeds the per-frame budget, or whose rate falls more
    /// than 10% below the stage before it. nil when every reporting stage keeps up.
    var bottleneck: String? {
        guard targetFPS > 0 else { return nil }
        let budget = 1000 / targetFPS
        var previous: Double?
        for stage in stages {
            if let ms = stage.ms, ms > budget { return stage.name }
            if let fps = stage.fps {
                if let previous, previous > 1, fps < previous * 0.9 { return stage.name }
                previous = fps
            }
        }
        return nil
    }

    var summary: String {
        let parts = stages.map { stage -> String in
            var values: [String] = []
            if let fps = stage.fps { values.append(String(format: "%.1f fps", fps)) }
            if let ms = stage.ms { values.append(String(format: "%.1f ms", ms)) }
            return values.isEmpty ? stage.name : "\(stage.name) \(values.joined(separator: "／"))"
        }
        let verdict = bottleneck.map { "，瓶頸：\($0)" } ?? String(format: "，各階段跟得上 %.0f fps", targetFPS)
        return "影像管線：" + parts.joined(separator: "，") + verdict
    }
}
