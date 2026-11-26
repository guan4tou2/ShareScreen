// ShareScreen macOS menu bar controller: M2 authenticated Windows input and arrangement.
// Mac virtual display streaming is reserved for M3.

import SwiftUI

// ─── FFI ─────────────────────────────────────────────────────────────
@_silgen_name("ss_arrange_drag")
func ss_arrange_drag(_ working: UnsafePointer<CChar>, _ id: UnsafePointer<CChar>, _ dx: Int64, _ dy: Int64)
    -> UnsafeMutablePointer<CChar>?

@_silgen_name("ss_arrange_magnetic_drag")
func ss_arrange_magnetic_drag(
    _ working: UnsafePointer<CChar>, _ id: UnsafePointer<CChar>, _ dx: Int64, _ dy: Int64, _ radius: Int64,
    _ attach: Bool
) -> UnsafeMutablePointer<CChar>?

@_silgen_name("ss_arrange_validate")
func ss_arrange_validate(_ working: UnsafePointer<CChar>) -> UnsafeMutablePointer<CChar>?

@_silgen_name("ss_detect_displays")
func ss_detect_displays() -> UnsafeMutablePointer<CChar>?

@_silgen_name("ss_demo_displayset")
func ss_demo_displayset() -> UnsafeMutablePointer<CChar>?

@_silgen_name("ss_string_free")
func ss_string_free(_ ptr: UnsafeMutablePointer<CChar>?)

// ─── 排列視窗（F12） ────────────────────────────────────────────────

struct ArrangeView: View {
    @ObservedObject var app: AppState
    @State private var draggingID: String?
    @State private var preview: AppState.DragPreview?
    @State private var dragScale: Double = 1
    @State private var zoom: Double = 1
    @State private var selectedID: String?
    @State private var editingBlock: AppState.Block?
    @State private var nameDraft = ""

    private var bounds: (minX: Int64, minY: Int64, maxX: Int64, maxY: Int64) {
        let xs = app.blocks.flatMap { [$0.x, $0.x + $0.width] }
        let ys = app.blocks.flatMap { [$0.y, $0.y + $0.height] }
        return (xs.min() ?? 0, ys.min() ?? 0, xs.max() ?? 0, ys.max() ?? 0)
    }
    private func edit(_ block: AppState.Block) {
        selectedID = block.id
        nameDraft = app.displayName(for: block)
        editingBlock = block
    }
    var body: some View {
        VStack(spacing: 8) {
            HStack {
                Label(
                    draggingID != nil && preview?.snapped == true ? "已吸附到螢幕邊緣" : "拖曳排列，放開自動貼齊",
                    systemImage: "rectangle.on.rectangle")
                Spacer()
                Slider(value: $zoom, in: 0.5...3).frame(width: 90).disabled(draggingID != nil).accessibilityLabel(
                    "排列畫布縮放")
                Text("\(Int(zoom*100))%").monospacedDigit().frame(width: 36)
                if let block = app.blocks.first(where: { $0.id == selectedID }) {
                    Button("螢幕名稱與詳細資訊") { edit(block) }
                } else {
                    Text("點選螢幕可修改名稱").foregroundStyle(.secondary)
                }
            }.font(.caption).frame(height: 28).padding(.horizontal, 16)
            GeometryReader { geo in
                let b = bounds
                let scale =
                    max(
                        0.1,
                        min(
                            geo.size.width / Double(b.maxX - b.minX + 320),
                            geo.size.height / Double(b.maxY - b.minY + 320))) * zoom
                ScrollView([.horizontal, .vertical]) {
                    ZStack(alignment: .topLeading) {
                        ForEach(app.blocks) { block in
                            let position = preview?.blocks.first(where: { $0.id == block.id }) ?? block
                            VStack(spacing: 6) {
                                if block.demo { Text("示範螢幕").font(.caption2).foregroundStyle(.orange) }
                                Image(systemName: app.displayIcon(for: block)).font(.title3)
                                Text(app.displayName(for: block)).font(.headline).lineLimit(2).multilineTextAlignment(
                                    .center)
                                Text(app.displaySource(for: block)).font(.caption).foregroundStyle(.secondary)
                                if block.dell && app.videoPhase != "active" {
                                    Text("Mac 延伸接收螢幕").font(.caption2).foregroundStyle(.blue)
                                }
                            }
                            .padding(8)
                            .frame(width: CGFloat(block.width) * scale, height: CGFloat(block.height) * scale)
                            .background(
                                RoundedRectangle(cornerRadius: 8).fill(
                                    block.id == app.receiverMonitor || block.dell
                                        ? Color.blue.opacity(0.22) : Color.secondary.opacity(0.15))
                            )
                            .overlay(
                                RoundedRectangle(cornerRadius: 8).strokeBorder(
                                    draggingID == block.id || selectedID == block.id
                                        ? Color.accentColor : Color.secondary, lineWidth: 2)
                            )
                            .clipped()
                            .offset(
                                x: CGFloat(position.x - b.minX + 160) * scale,
                                y: CGFloat(position.y - b.minY + 160) * scale
                            )
                            .accessibilityElement(children: .ignore)
                            .accessibilityLabel("\(app.displayName(for:block))，\(app.displaySource(for:block))")
                            .accessibilityHint("拖曳排列；按螢幕名稱與詳細資訊可重新命名")
                            .onTapGesture { selectedID = block.id }
                            .contextMenu { Button("螢幕名稱與詳細資訊") { edit(block) } }
                            .gesture(
                                DragGesture(coordinateSpace: .named("arrangement"))
                                    .onChanged { value in
                                        if draggingID == nil {
                                            draggingID = block.id
                                            selectedID = block.id
                                            dragScale = scale
                                        }
                                        guard draggingID == block.id else { return }
                                        preview = app.dragPreview(
                                            id: block.id, dx: Int64((value.translation.width / dragScale).rounded()),
                                            dy: Int64((value.translation.height / dragScale).rounded()),
                                            radius: Int64(ceil(18 / dragScale)))
                                    }
                                    .onEnded { value in
                                        let dx = Int64((value.translation.width / dragScale).rounded())
                                        let dy = Int64((value.translation.height / dragScale).rounded())
                                        app.drag(id: block.id, dx: dx, dy: dy, radius: Int64(ceil(18 / dragScale)))
                                        draggingID = nil
                                        preview = nil
                                    })
                        }
                        ForEach(DisplayPassage.shared(preview?.blocks ?? app.blocks)) { passage in
                            Path { path in
                                path.move(
                                    to: CGPoint(
                                        x: (passage.x1 - Double(b.minX) + 160) * scale,
                                        y: (passage.y1 - Double(b.minY) + 160) * scale))
                                path.addLine(
                                    to: CGPoint(
                                        x: (passage.x2 - Double(b.minX) + 160) * scale,
                                        y: (passage.y2 - Double(b.minY) + 160) * scale))
                            }.stroke(Color.green, lineWidth: 4).allowsHitTesting(false)
                            Image(
                                systemName: passage.x1 == passage.x2 ? "arrow.left.arrow.right" : "arrow.up.arrow.down"
                            )
                            .font(.caption).foregroundStyle(.green).padding(3).background(.background, in: Circle())
                            .accessibilityLabel("可雙向跨越的共同邊界")
                            .position(
                                x: ((passage.x1 + passage.x2) / 2 - Double(b.minX) + 160) * scale,
                                y: ((passage.y1 + passage.y2) / 2 - Double(b.minY) + 160) * scale
                            )
                            .allowsHitTesting(false)
                        }
                    }.frame(
                        width: max(geo.size.width, Double(b.maxX - b.minX + 320) * scale),
                        height: max(geo.size.height, Double(b.maxY - b.minY + 320) * scale), alignment: .topLeading
                    )
                    .coordinateSpace(name: "arrangement")
                }
            }
            if !app.nearGaps.isEmpty {
                ScrollView {
                    VStack(alignment: .leading, spacing: 6) {
                        ForEach(app.nearGaps) { gap in
                            HStack(alignment: .center) {
                                Label(app.gapMessage(gap), systemImage: "exclamationmark.triangle")
                                    .font(.caption).foregroundStyle(.orange).fixedSize(
                                        horizontal: false, vertical: true)
                                Spacer()
                                Button("貼齊此邊") { app.closeGap(gap) }
                            }
                        }
                    }.padding(.horizontal, 16)
                }.frame(maxHeight: min(96, CGFloat(app.nearGaps.count) * 44))
            }
        }
        .onAppear { app.validateLive() }
        .sheet(item: $editingBlock) { block in
            VStack(alignment: .leading, spacing: 14) {
                Text("螢幕名稱與詳細資訊").font(.headline)
                TextField("螢幕名稱", text: $nameDraft).textFieldStyle(.roundedBorder)
                Text("例如：MacBook Pro、Latitude 筆電、Dell。留空恢復自動名稱。").font(.caption).foregroundStyle(.secondary)
                Text("畫面來源：\(app.displaySource(for:block))\n邏輯尺寸：\(block.width) × \(block.height)\n縮放：\(block.ppi)%")
                    .font(.callout)
                DisclosureGroup("系統識別資訊") {
                    Text("\(block.name)\n\(block.id)").font(.caption).textSelection(.enabled)
                }
                HStack {
                    Spacer()
                    Button("取消") { editingBlock = nil }
                    Button("完成") {
                        app.renameDisplay(id: block.id, name: nameDraft)
                        editingBlock = nil
                    }.keyboardShortcut(.defaultAction)
                }
            }.padding(24).frame(width: 400)
        }
    }
}

struct ContentView: View {
    @ObservedObject var app: AppState
    @Environment(\.openWindow) private var openWindow

    var body: some View {
        VStack(spacing: 12) {
            HStack {
                Text("排列螢幕").font(.headline)
                Spacer()
                Text(
                    app.connectionState == "connected"
                        ? (app.videoPhase == "active" ? "已配對 · Mac 延伸模式" : "已配對 · Windows 模式") : "未連線 · 遠端示範預覽"
                )
                .font(.caption)
                .foregroundColor(.orange)
            }
            .padding([.leading, .trailing], 16)
            ArrangeView(app: app)
            Text(app.statusMessage)
                .font(.caption)
                .foregroundStyle(.secondary)
                .padding(.horizontal, 16)
            if let err = app.inlineError {
                HStack {
                    Image(systemName: "exclamationmark.triangle.fill")
                        .foregroundColor(.red)
                    Text("無法套用：\(err)").foregroundColor(.red)
                    Spacer()
                }
                .padding(.horizontal, 16)
            }
            HStack(spacing: 12) {
                Button("套用") { app.apply() }
                    .keyboardShortcut(.defaultAction)
                    .disabled(app.inlineError != nil)
                Button("取消") { app.cancel() }
                Button("還原預設") { app.restoreDefault() }
                Spacer()
                Button("重新偵測") { app.refreshDisplays() }
            }
            .padding(.bottom, 16)
        }
        .frame(minWidth: 700, minHeight: 420)
        .alert(
            item: Binding(
                get: { app.alertMessage.map { AlertItem(msg: $0) } },
                set: { app.alertMessage = $0?.msg }
            )
        ) { a in
            Alert(title: Text("ShareScreen"), message: Text(a.msg))
        }
    }
}

struct AlertItem: Identifiable {
    let msg: String
    var id: String { msg }
}

// ─── 主 App ─────────────────────────────────────────────────────────

struct MenuBarView: View {
    @ObservedObject var app: AppState
    @Environment(\.openWindow) private var openWindow

    var body: some View {
        VStack(alignment: .leading, spacing: 6) {
            Text("ShareScreen")
            Text(app.statusMessage).font(.caption)
            Divider()
            Button("Windows 模式") {
                app.chooseWindowsMode()
                openWindow(id: "connection")
                NSApplication.shared.activate(ignoringOtherApps: true)
            }
            Button("Mac 延伸模式") {
                openWindow(id: "connection")
                NSApplication.shared.activate(ignoringOtherApps: true)
            }
            Text(WorkspaceIssue.explain(app.videoMessage)?.title ?? app.videoMessage).font(.caption)
            Menu("速度快捷調整") {
                ForEach(SpeedPreset.allCases) { preset in Button(preset.rawValue) { app.applySpeedPreset(preset) } }
            }
            Divider()
            Button("連接狀態") {
                openWindow(id: "connection-status")
                NSApplication.shared.activate(ignoringOtherApps: true)
            }
            Button("開啟工作區") {
                openWindow(id: "connection")
                NSApplication.shared.activate(ignoringOtherApps: true)
            }
            Button("停止控制 · Ctrl＋Option＋Escape") { app.stopControl() }.disabled(!app.controlling)
            Text(app.remoteOwnership ? "目前控制 Windows" : app.controlling ? "控制已啟用 · 本機游標" : app.connectionMessage).font(
                .caption)
            Button("設定 — 排列螢幕") {
                openWindow(id: "arrange")
                NSApplication.shared.activate(ignoringOtherApps: true)
            }
            Divider()
            Button("重新檢查顯示器") { app.refreshDisplays() }
            Button("離開") {
                app.disconnect()
                NSApplication.shared.terminate(nil)
            }
        }
        .padding()
    }
}

@main
struct ShareScreenApp: App {
    @NSApplicationDelegateAdaptor(AppDelegate.self) var delegate
    @StateObject private var app: AppState = AppState()

    var body: some Scene {
        Window("ShareScreen 工作區", id: "connection") { ConnectionView(app: app) }
            .defaultSize(width: 760, height: 700)
        MenuBarExtra {
            MenuBarView(app: app)
        } label: {
            StartupMenuLabel()
        }
        Window("排列螢幕", id: "arrange") {
            ContentView(app: app)
        }
        .defaultSize(width: 900, height: 520)
        Window("連接狀態", id: "connection-status") { ConnectionStatusView(app: app) }
            .defaultSize(width: 780, height: 720)
    }

}

private struct StartupMenuLabel: View {
    @Environment(\.openWindow) private var openWindow
    @State private var opened = false

    var body: some View {
        Image(systemName: "display")
            .onAppear {
                guard !opened else { return }
                opened = true
                showConnection()
            }
            .onReceive(NotificationCenter.default.publisher(for: .shareScreenReopen)) { _ in
                showConnection()
            }
    }

    private func showConnection() {
        openWindow(id: "connection")
        NSApplication.shared.activate(ignoringOtherApps: true)
    }
}

private extension Notification.Name {
    static let shareScreenReopen = Notification.Name("ShareScreen.reopenConnection")
}

final class AppDelegate: NSObject, NSApplicationDelegate {
    func applicationDidFinishLaunching(_ notification: Notification) {
        NSApplication.shared.activate(ignoringOtherApps: true)
    }

    func applicationShouldHandleReopen(_ sender: NSApplication, hasVisibleWindows flag: Bool) -> Bool {
        NotificationCenter.default.post(name: .shareScreenReopen, object: nil)
        return true
    }
}
