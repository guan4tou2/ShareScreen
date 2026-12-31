import AppKit
import SwiftUI

struct ArrangeView: View {
    @ObservedObject var app: AppState
    @State private var draggingID: String?
    @State private var preview: AppState.DragPreview?
    @State private var dragScale: Double = 1
    @State private var zoom: Double = 1
    @Binding var selectedID: String?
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
            }.font(.caption).frame(height: 28).padding(.horizontal, 16)
            GeometryReader { geo in
                let b = bounds
                let scale =
                    max(
                        0.1,
                        min(
                            geo.size.width / Double(b.maxX - b.minX + 320),
                            geo.size.height / Double(b.maxY - b.minY + 320))) * zoom
                if app.blocks.isEmpty {
                    VStack(spacing: 8) {
                        Image(systemName: "display.trianglebadge.exclamationmark").font(.title2)
                        Text("尚未取得螢幕資訊")
                        Hint("按「重新偵測」讀取這台 Mac 與對方的螢幕。")
                    }.frame(maxWidth: .infinity, maxHeight: .infinity)
                }
                ScrollView([.horizontal, .vertical]) {
                    ZStack(alignment: .topLeading) {
                        ForEach(app.blocks) { block in
                            let position = preview?.blocks.first(where: { $0.id == block.id }) ?? block
                            VStack(spacing: 6) {
                                if block.demo { Text("示範螢幕").font(.caption2).foregroundStyle(WorkspacePalette.warn) }
                                Image(systemName: app.displayIcon(for: block)).font(.title3)
                                Text(app.displayName(for: block)).font(.headline).lineLimit(2).multilineTextAlignment(
                                    .center)
                                Text(app.displaySource(for: block)).font(.caption).foregroundStyle(.secondary)
                                if block.dell && app.videoPhase != .active {
                                    Text("Mac 延伸接收螢幕").font(.caption2).foregroundStyle(.blue)
                                }
                            }
                            .padding(8)
                            .frame(width: CGFloat(block.width) * scale, height: CGFloat(block.height) * scale)
                            .background(
                                ScreenFrame(
                                    app: app, block: block,
                                    highlighted: draggingID == block.id || selectedID == block.id)
                            )
                            .overlay { ScreenBadges(app: app, block: block) }
                            .clipped()
                            .offset(
                                x: CGFloat(position.x - b.minX + 160) * scale,
                                y: CGFloat(position.y - b.minY + 160) * scale
                            )
                            .accessibilityElement(children: .ignore)
                            .accessibilityLabel("\(app.displayName(for:block))，\(app.displaySource(for:block))")
                            .accessibilityHint("選取後在資訊面板查看與重新命名；拖曳排列")
                            .accessibilityAddTraits(.isButton)
                            .accessibilityAddTraits(selectedID == block.id ? .isSelected : [])
                            .accessibilityAction { selectedID = block.id }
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
                            }.stroke(WorkspacePalette.ok, lineWidth: 4).allowsHitTesting(false)
                            Image(
                                systemName: passage.x1 == passage.x2 ? "arrow.left.arrow.right" : "arrow.up.arrow.down"
                            )
                            .font(.caption).foregroundStyle(WorkspacePalette.ok).padding(3).background(
                                .background, in: Circle()
                            )
                            .accessibilityLabel("可雙向跨越的共同邊界")
                            .position(
                                x: ((passage.x1 + passage.x2) / 2 - Double(b.minX) + 160) * scale,
                                y: ((passage.y1 + passage.y2) / 2 - Double(b.minY) + 160) * scale
                            )
                            .allowsHitTesting(false)
                        }
                        // "貼齊此邊" beside the gap it closes; hidden while a screen is dragged.
                        if preview == nil {
                            ForEach(app.nearGaps) { gap in
                                if let mid = ArrangementGaps.midpoint(gap, in: app.blocks) {
                                    Button("貼齊此邊") { app.closeGap(gap) }
                                        .buttonStyle(WorkspaceButtonStyle(.primary))
                                        .help(app.gapMessage(gap))
                                        .accessibilityLabel("貼齊此邊：" + app.gapMessage(gap))
                                        .position(
                                            x: (mid.x - Double(b.minX) + 160) * scale,
                                            y: (mid.y - Double(b.minY) + 160) * scale)
                                }
                            }
                        }
                        if app.controlling {
                            CursorDot(app: app, origin: CGPoint(x: Double(b.minX), y: Double(b.minY)), scale: scale)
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
                            Label(app.gapMessage(gap), systemImage: "exclamationmark.triangle")
                                .font(.caption).foregroundStyle(WorkspacePalette.warn).fixedSize(
                                    horizontal: false, vertical: true)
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

/// The arrangement canvas with its buttons, inside the Displays tab (0.15).
struct ArrangementEditor: View {
    @ObservedObject var app: AppState
    @State private var selectedID: String?

    var body: some View {
        VStack(spacing: 12) {
            HStack {
                Spacer()
                Text(
                    app.connectionState == .connected
                        ? "已連線，" + (app.videoPhase == .active ? WorkspaceUI.macMode : WorkspaceUI.windowsMode)
                        : "未連線，對方螢幕為示範"
                )
                .font(.caption)
                .foregroundColor(app.connectionState == .connected ? WorkspacePalette.muted : WorkspacePalette.warn)
            }
            .padding([.leading, .trailing], 16)
            ViewThatFits(in: .horizontal) {
                HStack(alignment: .top, spacing: 12) {
                    ArrangeView(app: app, selectedID: $selectedID).frame(minWidth: 520)
                    ScreenInspector(app: app, selectedID: selectedID).frame(width: 240)
                }
                VStack(spacing: 12) {
                    ArrangeView(app: app, selectedID: $selectedID).frame(minHeight: 320)
                    ScreenInspector(app: app, selectedID: selectedID)
                }
            }
            Text(app.statusMessage)
                .font(.caption)
                .foregroundStyle(.secondary)
                .padding(.horizontal, 16)
            if let err = app.inlineError {
                HStack {
                    Image(systemName: "exclamationmark.triangle.fill")
                        .foregroundColor(WorkspacePalette.dangerInk)
                    Text("無法套用：\(err)").foregroundColor(WorkspacePalette.dangerInk)
                    Spacer()
                }
                .padding(.horizontal, 16)
            }
            HStack(spacing: 12) {
                Button("套用") { app.apply() }
                    .keyboardShortcut(.defaultAction)
                    .disabled(app.inlineError != nil || !app.arrangementChanged)
                    .help(app.arrangementChanged ? "保存目前的排列" : "排列沒有變更")
                Button("取消") { app.cancel() }
                Button("還原預設") { app.restoreDefault() }
                Spacer()
                Button("重新偵測") { app.refreshDisplays() }
            }
            .padding(.bottom, 16)
        }
        .frame(minHeight: 460)
    }
}

/// Hue and corner mark that tell the two computers' screens apart.
enum ScreenStyle {
    static func fill(local: Bool) -> Color {
        local ? Color.blue.opacity(0.16) : Color.teal.opacity(0.18)
    }
    static func systemIcon(local: Bool, peer: String?) -> String {
        local || peer == "macos" ? "applelogo" : "pc"
    }
}

/// The fill and border of one screen on the canvas.
private struct ScreenFrame: View {
    @ObservedObject var app: AppState
    let block: AppState.Block
    let highlighted: Bool
    var body: some View {
        let extending = app.isExtending(block)
        let border: Color = highlighted || extending ? WorkspacePalette.accent : WorkspacePalette.line
        RoundedRectangle(cornerRadius: 8).fill(ScreenStyle.fill(local: app.isLocal(block)))
            .overlay(RoundedRectangle(cornerRadius: 8).strokeBorder(border, lineWidth: extending ? 3 : 2))
    }
}

/// The computer mark in the corner and, while extending, the stream label.
/// Where the pointer is while control runs. Only this dot redraws, five times a second; the
/// pointer itself is read on the main thread, where the event tap moves it.
private struct CursorDot: View {
    let app: AppState
    let origin: CGPoint
    let scale: Double
    var body: some View {
        TimelineView(.periodic(from: .now, by: 0.2)) { _ in
            let point = app.input.point
            Circle().fill(WorkspacePalette.accent).frame(width: 10, height: 10)
                .overlay(Circle().stroke(Color.white.opacity(0.9), lineWidth: 1.5))
                .position(x: (point.x - origin.x + 160) * scale, y: (point.y - origin.y + 160) * scale)
        }
        .allowsHitTesting(false)
        .accessibilityHidden(true)
    }
}

private struct ScreenBadges: View {
    @ObservedObject var app: AppState
    let block: AppState.Block
    var body: some View {
        let icon = ScreenStyle.systemIcon(local: app.isLocal(block), peer: app.peerPlatform)
        ZStack {
            Image(systemName: icon).font(.caption).foregroundStyle(.secondary).padding(6)
                .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .topTrailing)
                .accessibilityHidden(true)
            if app.isExtending(block) {
                Text(app.displayStream.profile.label).font(.caption).padding(.horizontal, 6)
                    .background(Capsule().fill(WorkspacePalette.accentTint)).padding(6)
                    .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .bottom)
            }
        }.allowsHitTesting(false)
    }
}

/// Details of the selected screen, beside the canvas or under it when the window is narrow.
struct ScreenInspector: View {
    @ObservedObject var app: AppState
    let selectedID: String?
    @State private var name = ""
    var body: some View {
        VStack(alignment: .leading, spacing: 10) {
            if let block = app.blocks.first(where: { $0.id == selectedID }) {
                TextField("螢幕名稱", text: $name).textFieldStyle(.roundedBorder)
                    .onSubmit { app.renameDisplay(id: block.id, name: name) }
                    .onAppear { name = app.displayName(for: block) }
                    .onChange(of: selectedID) { _ in name = app.displayName(for: block) }
                    .help("按 Return 修改，按套用保存；留空恢復自動名稱")
                Label(
                    app.displaySource(for: block),
                    systemImage: ScreenStyle.systemIcon(local: app.isLocal(block), peer: app.peerPlatform))
                Text("\(block.width) × \(block.height)，縮放 \(block.ppi)%").font(.callout).foregroundStyle(.secondary)
                if app.remoteMonitors.contains(where: { $0.id == block.id }) {
                    Button(block.id == app.receiverMonitor ? "已是延伸目標" : "設為延伸目標") {
                        app.selectReceiver(block.id)
                    }.disabled(block.id == app.receiverMonitor || !app.videoPhase.isSettled)
                    QualityQuickPicker(app: app, stream: app.stream)
                }
            } else {
                Hint("點選螢幕查看名稱、尺寸與延伸設定。")
            }
        }
        .frame(maxWidth: .infinity, alignment: .leading)
        .padding(12)
        .background(RoundedRectangle(cornerRadius: WorkspaceUI.radiusCard).fill(WorkspacePalette.card))
        .overlay(RoundedRectangle(cornerRadius: WorkspaceUI.radiusCard).stroke(WorkspacePalette.line))
    }
}

/// The three quality choices, for the inspector.
private struct QualityQuickPicker: View {
    let app: AppState
    @ObservedObject var stream: StreamStore
    var body: some View {
        Picker(
            "延伸畫質",
            selection: Binding(
                get: { QualityPreset.matching(stream.profile) },
                set: { preset in if let preset { stream.profile = preset.applied(to: stream.profile) } })
        ) {
            ForEach(QualityPreset.allCases) { Text($0.title).tag(Optional($0)) }
            if QualityPreset.matching(stream.profile) == nil { Text("自訂").tag(QualityPreset?.none) }
        }.disabled(!stream.phase.isSettled).onChange(of: stream.profile) { _ in
            app.saveConnectionSettings()
            app.restartStreamIfLive()
        }
    }
}
