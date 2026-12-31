import AppKit
import SwiftUI

struct SpeedControls: View {
    @ObservedObject var app: AppState
    var body: some View {
        VStack(alignment: .leading, spacing: 10) {
            HStack {
                Text(WorkspaceUI.speed)
                ForEach(SpeedPreset.allCases) { preset in Button(preset.rawValue) { app.applySpeedPreset(preset) } }
                Spacer()
                Button(WorkspaceUI.resetSpeed) { app.applySpeedPreset(.standard) }
            }
            HStack {
                Text(WorkspaceUI.pointer)
                Spacer()
                Text(String(format: "%.1f×", app.pointerGain)).monospacedDigit()
            }
            Slider(
                value: $app.pointerGain, in: Double(WorkspaceUI.pointerMin) / 10...Double(WorkspaceUI.pointerMax) / 10,
                step: 0.1
            ).accessibilityLabel("\(app.peerName)游標移動速度")
                .onChange(of: app.pointerGain) { _ in app.updateInputTuning() }
            HStack {
                Text(WorkspaceUI.scroll)
                Spacer()
                Text(String(format: "%.2g×", app.scrollGain)).monospacedDigit()
            }
            Slider(
                value: $app.scrollGain, in: Double(WorkspaceUI.scrollMin) / 20...Double(WorkspaceUI.scrollMax) / 20,
                step: 0.05
            ).accessibilityLabel("\(app.peerName)捲動速度")
                .onChange(of: app.scrollGain) { _ in app.updateInputTuning() }
            HStack {
                Text("立即套用並保存，只影響\(app.peerName)上的游標與捲動。本機使用 macOS 自己的游標速度。").font(.caption).foregroundStyle(
                    .secondary)
            }
            if app.sharedPeerInput {
                HStack {
                    Text("\(app.peerName)的滑鼠")
                    Spacer()
                    Text(String(format: "%.1f×", app.sharedMouseGain)).monospacedDigit()
                }
                Slider(value: $app.sharedMouseGain, in: InputTuning.sharedRange, step: 0.1)
                    .accessibilityLabel("\(app.peerName)的滑鼠移動速度")
                    .onChange(of: app.sharedMouseGain) { _ in app.updateInputTuning() }
                Text("用\(app.peerName)的滑鼠操作這個游標時的速度。比觸控板快就調低。").font(.caption).foregroundStyle(.secondary)
            }
        }
    }
}

struct ScreenMapPreview: View {
    let app: AppState
    // Names and sources read the arrangement, the stream and the peer's monitors.
    @ObservedObject var arrangement: ArrangementStore
    @ObservedObject var stream: StreamStore
    @ObservedObject var connection: ConnectionStore
    init(app: AppState) {
        self.app = app
        arrangement = app.arrangement
        stream = app.stream
        connection = app.connection
    }
    var body: some View {
        GeometryReader { geo in
            let blocks = arrangement.blocks
            let minX = blocks.map(\.x).min() ?? 0
            let minY = blocks.map(\.y).min() ?? 0
            let maxX = blocks.map { $0.x + $0.width }.max() ?? 1
            let maxY = blocks.map { $0.y + $0.height }.max() ?? 1
            let scale = min(geo.size.width / Double(max(1, maxX - minX)), geo.size.height / Double(max(1, maxY - minY)))
            ZStack(alignment: .topLeading) {
                ForEach(blocks) { block in
                    VStack(spacing: 3) {
                        Text(app.displayName(for: block)).font(.caption).lineLimit(2)
                        if block.id == stream.receiverMonitor || block.dell {
                            Text(stream.phase == .active ? WorkspaceUI.macMode : "接收螢幕").font(.caption2)
                        } else {
                            Text(app.displaySource(for: block)).font(.caption2).foregroundStyle(.secondary)
                        }
                    }.frame(width: Double(block.width) * scale, height: Double(block.height) * scale)
                        .background(
                            RoundedRectangle(cornerRadius: 5).fill(
                                block.dell ? Color.blue.opacity(0.2) : Color.secondary.opacity(0.12))
                        )
                        .overlay(RoundedRectangle(cornerRadius: 5).strokeBorder(.secondary))
                        .offset(x: Double(block.x - minX) * scale, y: Double(block.y - minY) * scale)
                }
                ForEach(DisplayPassage.shared(blocks)) { passage in
                    Path { path in
                        path.move(
                            to: CGPoint(x: (passage.x1 - Double(minX)) * scale, y: (passage.y1 - Double(minY)) * scale))
                        path.addLine(
                            to: CGPoint(x: (passage.x2 - Double(minX)) * scale, y: (passage.y2 - Double(minY)) * scale))
                    }.stroke(WorkspacePalette.ok, lineWidth: 3)
                }
            }
        }.frame(height: 150).accessibilityElement(children: .ignore)
            .accessibilityLabel(
                "螢幕排列預覽，共 \(arrangement.blocks.count) 個螢幕，\(DisplayPassage.shared(arrangement.blocks).count) 條可跨越邊界")
    }
}

/// The path the shared connection takes, with a short hint when it runs over Wi-Fi.
struct LinkPanel: View {
    @ObservedObject var app: AppState
    var body: some View {
        VStack(alignment: .leading, spacing: 6) {
            Text(app.linkOverview.title).font(.callout)
            Text(app.linkOverview.detail).font(.caption).foregroundStyle(.secondary)
        }
    }
}

enum InstallationContext {
    static var fixedLocation: Bool {
        let path = URL(fileURLWithPath: Bundle.main.bundlePath).standardizedFileURL.path
        return path == "/Applications/ShareScreen.app"
            || path
                == FileManager.default.homeDirectoryForCurrentUser.appendingPathComponent(
                    "Applications/ShareScreen.app"
                ).path
    }
    static func exportWindowsInstaller(_ installer: URL) {
        let panel = NSSavePanel()
        panel.nameFieldStringValue = "ShareScreenSetup-Windows-x64.exe"
        panel.title = "儲存 Windows 安裝檔"
        panel.canCreateDirectories = true
        guard panel.runModal() == .OK, let destination = panel.url else { return }
        guard destination.standardizedFileURL != installer.standardizedFileURL else { return }
        do {
            let data = try Data(contentsOf: installer)
            try data.write(to: destination, options: .atomic)
            NSWorkspace.shared.activateFileViewerSelecting([destination])
        } catch {
            let alert = NSAlert()
            alert.messageText = "無法儲存安裝檔"
            alert.informativeText = "請選擇可寫入的資料夾或 USB 隨身碟，再重試。"
            alert.runModal()
        }
    }
    static func showCurrent() { NSWorkspace.shared.activateFileViewerSelecting([Bundle.main.bundleURL]) }
    static func showApplications() { NSWorkspace.shared.open(URL(fileURLWithPath: "/Applications", isDirectory: true)) }
}
