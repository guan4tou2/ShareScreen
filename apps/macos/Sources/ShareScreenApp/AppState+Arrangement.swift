import AppKit
import ShareScreenFFI
import SwiftUI

/// 螢幕排列：預設配置、拖曳、命名、套用／取消，以及載入已驗證的 對方螢幕。
extension AppState {
    func updateDefault() {
        struct Reply: Decodable {
            let ok: Bool
            let demo: Bool
            let display_set: DisplaySetJSON
        }
        guard let data = demoProvider().data(using: .utf8),
            let reply = try? JSONDecoder().decode(Reply.self, from: data), reply.ok, reply.demo
        else {
            statusMessage = "無法讀取本機顯示器；可重新偵測"
            return
        }
        func make(_ display: DisplaySetJSON.Display, dell: Bool) -> Block {
            Block(
                id: display.id, name: display.name, x: display.logical.x, y: display.logical.y,
                width: display.logical.size.width, height: display.logical.size.height,
                ppi: display.ppi.scaled, dell: dell)
        }
        var list = [make(reply.display_set.mac, dell: false), make(reply.display_set.latitude, dell: false)]
        if let dell = reply.display_set.dell { list.append(make(dell, dell: true)) }
        let native = physicalDisplays
        if !native.isEmpty {
            list = native.map(\.block)
            if let right = list.max(by: { $0.x + $0.width < $1.x + $1.width }) {
                let demos =
                    [make(reply.display_set.latitude, dell: false)]
                    + (reply.display_set.dell.map { [make($0, dell: true)] } ?? [])
                var nextX = right.x + right.width
                for var demo in demos.prefix(max(0, 8 - list.count)) {
                    demo.x = nextX
                    demo.y = right.y
                    list.append(demo)
                    nextX += demo.width
                }
            }
        }
        if let data = try? JSONEncoder().encode(Arrangement(blocks: list)),
            let json = String(data: data, encoding: .utf8), Self.validationError(json) == nil
        {
            defaultJSON = json
        }
    }

    func useDefault() {
        guard let json = defaultJSON else {
            inlineError = "未取得可用排列，請重新偵測"
            return
        }
        layout = LayoutState(baseline: json, working: json)
        reloadWorking()
        statusMessage = "排列預覽，對方螢幕為示範；連線後載入實際配置"
    }

    /// Refresh discovery without erasing saved or in-progress arrangements.
    func refreshDisplays() {
        if connectionState == "connected" {
            stopMacMode(resumeControl: false)
            stopControl()
            loadRemoteLayout()
        } else {
            updateDefault()
            if blocks.isEmpty { useDefault() } else { statusMessage = "已重新偵測；目前排列保留，可按還原預設使用新配置" }
        }
    }

    /// A device connected for the first time has no saved arrangement. Its screens are already
    /// placed to the right of the Mac; saving that at once lets control start without a visit
    /// to the arrangement page. A saved arrangement is never replaced.
    static func appliesDefaultLayout(saved: String?, working: String, demo: Bool) -> Bool {
        saved == nil && !demo && validationError(working) == nil
    }
    static func validationError(_ json: String) -> String? {
        let result = json.withCString { withFFI(ss_arrange_validate($0)) }
        guard let data = result.data(using: .utf8),
            let object = try? JSONSerialization.jsonObject(with: data) as? [String: Any]
        else {
            return "排列驗證失敗"
        }
        return object["ok"] as? Bool == true ? nil : object["error"] as? String ?? "排列格式無效"
    }

    func reloadWorking() {
        guard let data = layout.working.data(using: .utf8),
            let arrangement = try? JSONDecoder().decode(Arrangement.self, from: data)
        else {
            blocks = []
            inlineError = "排列格式無效"
            return
        }
        blocks = arrangement.blocks
        validateLive()
    }
    func validateLive() {
        inlineError = Self.validationError(layout.working).map { raw in
            blocks.sorted { $0.name.count > $1.name.count }.reduce(raw) { message, block in
                block.name.isEmpty
                    ? message : message.replacingOccurrences(of: block.name, with: displayName(for: block))
            }
        }
    }

    struct DragPreview {
        let blocks: [Block]
        let snapped: Bool
    }
    var nearGaps: [ArrangementGaps.Gap] {
        ArrangementGaps.nearby(blocks, anchor: blocks.first(where: { $0.id.hasPrefix("cg-") })?.id ?? blocks.first?.id)
    }
    func gapMessage(_ gap: ArrangementGaps.Gap) -> String {
        let first = blocks.first(where: { $0.id == gap.firstID }).map { displayName(for: $0) } ?? "螢幕"
        let second = blocks.first(where: { $0.id == gap.secondID }).map { displayName(for: $0) } ?? "螢幕"
        return "\(first) 與 \(second) 還隔 \(gap.distance) 點，游標無法直接跨越。"
    }
    func closeGap(_ gap: ArrangementGaps.Gap) {
        guard let block = blocks.first(where: { $0.id == gap.movingID }),
            let preview = dragPreview(id: gap.movingID, dx: gap.dx, dy: gap.dy, radius: 0),
            let moved = preview.blocks.first(where: { $0.id == gap.movingID }), moved.x == block.x + gap.dx,
            moved.y == block.y + gap.dy,
            let data = try? JSONEncoder().encode(Arrangement(blocks: preview.blocks)),
            let json = String(data: data, encoding: .utf8), Self.validationError(json) == nil
        else {
            inlineError = "此邊緣有其他螢幕阻擋，請拖曳調整排列"
            return
        }
        drag(id: gap.movingID, dx: gap.dx, dy: gap.dy, radius: 0)
    }
    func dragPreview(id: String, dx: Int64, dy: Int64, radius: Int64, attach: Bool = false) -> DragPreview? {
        let result = layout.working.withCString { json in
            id.withCString { withFFI(ss_arrange_magnetic_drag(json, $0, dx, dy, radius, attach)) }
        }
        struct Response: Decodable {
            let ok: Bool
            let snapped: Bool?
            let working: Arrangement?
        }
        guard let data = result.data(using: .utf8), let response = try? JSONDecoder().decode(Response.self, from: data),
            response.ok, let working = response.working
        else { return nil }
        return DragPreview(blocks: working.blocks, snapped: response.snapped ?? false)
    }
    func drag(id: String, dx: Int64, dy: Int64, radius: Int64 = 24) {
        stopMacMode(resumeControl: false)
        stopControl()
        guard let preview = dragPreview(id: id, dx: dx, dy: dy, radius: radius, attach: true),
            let data = try? JSONEncoder().encode(Arrangement(blocks: preview.blocks)),
            let json = String(data: data, encoding: .utf8)
        else {
            inlineError = "拖曳超出可用範圍"
            return
        }
        layout.replaceWorking(json)
        reloadWorking()
        statusMessage = preview.snapped ? "已貼齊鄰近螢幕，按套用保存排列" : "已保留可用位置"
    }
    private func nameKey(id: String) -> String {
        if let stable = remoteMonitors.first(where: { $0.id == id })?.stable_id,
            remoteMonitors.filter({ $0.stable_id == stable }).count == 1
        {
            return "windows:" + stable
        }
        if let stable = displayBindings.first(where: { $0.value == id })?.key { return "windows:" + stable }
        if let native = physicalDisplays.first(where: { $0.block.id == id }) { return "mac:" + (native.stableID ?? id) }
        return "id:" + id
    }
    private func automaticDisplayName(_ block: Block) -> String {
        let monitor = remoteMonitors.first(where: { $0.id == block.id })
        let windows =
            monitor != nil || block.dell || block.demo || displayBindings.values.contains(block.id)
            || block.name.contains("\\")
        return DisplayLabels.name(
            raw: monitor?.name ?? block.name, windows: windows, internalDisplay: monitor?.is_internal,
            external: monitor?.is_internal == false, hostName: windows ? "" : localDisplayHostName)
    }
    func displayName(for block: Block) -> String {
        if let custom = displayNames[nameKey(id: block.id)], !custom.isEmpty { return custom }
        let name = automaticDisplayName(block)
        let same = blocks.filter { automaticDisplayName($0) == name }.sorted { nameKey(id: $0.id) < nameKey(id: $1.id) }
        if same.count > 1, let index = same.firstIndex(where: { $0.id == block.id }) { return "\(name) \(index+1)" }
        return name
    }
    func displayIcon(for block: Block) -> String {
        if let native = physicalDisplays.first(where: { $0.block.id == block.id }) {
            return CGDisplayIsBuiltin(native.displayID) != 0 ? "laptopcomputer" : "display"
        }
        return remoteMonitors.first(where: { $0.id == block.id })?.is_internal == true ? "laptopcomputer" : "display"
    }
    func monitorName(_ monitor: RemoteMonitor) -> String {
        if let block = blocks.first(where: { $0.id == monitor.id }) { return displayName(for: block) }
        return displayNames[nameKey(id: monitor.id)]
            ?? DisplayLabels.name(
                raw: monitor.name, windows: true,
                internalDisplay: monitor.is_internal, external: monitor.is_internal == false, hostName: "")
    }
    func displaySource(for block: Block) -> String {
        if block.id == receiverMonitor && videoPhase == "active" { return WorkspaceUI.macMode }
        if remoteMonitors.contains(where: { $0.id == block.id }) || displayBindings.values.contains(block.id)
            || block.name.contains("\\") || block.dell || block.demo
        {
            return "對方桌面"
        }
        return "本機桌面"
    }
    func renameDisplay(id: String, name: String) {
        let value = name.trimmingCharacters(in: .whitespacesAndNewlines)
        let key = nameKey(id: id)
        if value.isEmpty { displayNames.removeValue(forKey: key) } else { displayNames[key] = String(value.prefix(48)) }
        statusMessage = "名稱已修改，按套用保存；留空可恢復自動名稱"
    }
    /// The arrangement or a screen name differs from what was last applied, or nothing is saved yet.
    var arrangementChanged: Bool {
        layout.working != layout.baseline || displayNames != baselineDisplayNames
            || !FileManager.default.fileExists(atPath: store.fileURL.path)
    }
    func apply() {
        guard arrangementChanged else {
            statusMessage = "排列與上次套用的相同，不需要套用"
            return
        }
        // An invalid draft changes nothing, not even the control in use.
        validateLive()
        guard inlineError == nil else { return }
        let wasExtended = videoPhase == "active"
        let wasControlling = controlling && !wasExtended
        stopMacMode(resumeControl: false)
        stopControl()
        var config: StoredConfigV1
        if case .found(let existing) = store.load() { config = existing } else { config = StoredConfigV1() }
        config.layout = layout.working
        config.displayNames = displayNames
        fillConnectionSettings(&config)
        config.savedAt = UInt64(Date().timeIntervalSince1970 * 1000)
        do {
            try store.save(config)
            layout.commit()
            baselineDisplayNames = displayNames
            let time = Date().formatted(date: .omitted, time: .shortened)
            savedAtText = time
            statusMessage =
                "已於 \(time) 套用排列"
                + (wasControlling ? "；鍵鼠控制以新排列繼續" : wasExtended ? "；延伸桌面已停止，請重新開啟以使用新排列" : "")
            // Control picks up the new arrangement at once instead of waiting for a restart.
            if wasControlling { DispatchQueue.main.async { [weak self] in self?.startControl() } }
        } catch { alertMessage = "保存失敗：\(error)" }
    }
    func cancel() {
        stopMacMode(resumeControl: false)
        stopControl()
        layout.cancel()
        displayNames = baselineDisplayNames
        if case .found(let config) = store.load() { displayBindings = config.displayBindings ?? [:] }
        reloadWorking()
        statusMessage = "已還原上次套用的排列與名稱"
    }
    func restoreDefault() {
        stopMacMode(resumeControl: false)
        stopControl()
        guard let json = defaultJSON else { return }
        layout.restoreDefault(json)
        reloadWorking()
        statusMessage = "已還原預設預覽，按套用才會保存"
    }

    /// Replace demo inventory with authenticated Windows monitors. Saved positions survive if IDs match.
    func loadRemoteLayout() {
        guard connectionState == "connected", !remoteMonitors.isEmpty else {
            connectionMessage = "請先連線並取得對方螢幕資訊"
            return
        }
        let native = physicalDisplays
        let remoteIDs = Set(remoteMonitors.map(\.id))
        let fallback = blocks.first {
            !$0.demo && !remoteIDs.contains($0.id) && !displayBindings.values.contains($0.id)
        }
        let local = native.isEmpty ? fallback.map { [$0] } ?? [] : native.map(\.block)
        guard !local.isEmpty, local.count + remoteMonitors.count <= 8 else {
            connectionMessage = "目前支援一台 Mac 與一台 Windows，合計最多 8 個螢幕；不限定品牌或筆電／桌機。"
            return
        }
        guard Set(blocks.map(\.id)).count == blocks.count,
            remoteIDs.count == remoteMonitors.count, remoteIDs.isDisjoint(with: Set(local.map(\.id)))
        else {
            connectionMessage = "螢幕識別碼重複，無法建立排列"
            return
        }
        let current = Dictionary(uniqueKeysWithValues: blocks.map { ($0.id, $0) })
        var arranged = local.map { native -> Block in
            var block = native
            if let prior = current[block.id] {
                block.x = prior.x
                block.y = prior.y
            }
            return block
        }
        let right = local.max(by: { $0.x + $0.width < $1.x + $1.width })!
        var nextX = right.x + right.width
        var defaults = local
        let external = remoteMonitors.filter { $0.is_internal == false }
        if !remoteIDs.contains(receiverMonitor), external.count == 1 { receiverMonitor = external[0].id }
        let ordered = remoteMonitors.enumerated().sorted { a, b in
            if (a.element.is_internal == true) != (b.element.is_internal == true) {
                return a.element.is_internal == true
            }
            return a.offset < b.offset
        }.map(\.element)
        let stableCounts = Dictionary(grouping: remoteMonitors.compactMap(\.stable_id), by: { $0 }).mapValues(\.count)
        var nextBindings: [String: String] = [:]
        for monitor in ordered {
            guard (1...32768).contains(monitor.width), (1...32768).contains(monitor.height),
                (-1_073_741_824...1_073_741_824).contains(monitor.x),
                (-1_073_741_824...1_073_741_824).contains(monitor.y),
                (50...400).contains(monitor.scale)
            else {
                connectionMessage = "對方螢幕資料無效"
                return
            }
            let width = max(1, monitor.width * 100 / Int64(monitor.scale))
            let height = max(1, monitor.height * 100 / Int64(monitor.scale))
            let stable = monitor.stable_id.flatMap { stableCounts[$0] == 1 ? $0 : nil }
            let savedID = stable.flatMap { displayBindings[$0] }
            let reusedByOther = stable != nil && savedID == nil && displayBindings.values.contains(monitor.id)
            let prior = reusedByOther ? nil : current[savedID ?? monitor.id]
            if let stable { nextBindings[stable] = monitor.id }
            let base = Block(
                id: monitor.id, name: monitor.name, x: nextX, y: right.y, width: width, height: height,
                ppi: monitor.scale, dell: monitor.id == receiverMonitor)
            defaults.append(base)
            var block = base
            block.x = prior?.x ?? nextX
            block.y = prior?.y ?? right.y
            arranged.append(block)
            nextX += width
        }
        if let data = try? JSONEncoder().encode(Arrangement(blocks: arranged)),
            let json = String(data: data, encoding: .utf8)
        {
            layout.replaceWorking(json)
            demoMode = false
            displayBindings = nextBindings
            if let data = try? JSONEncoder().encode(Arrangement(blocks: defaults)),
                let value = String(data: data, encoding: .utf8), Self.validationError(value) == nil
            {
                defaultJSON = value
            }
            reloadWorking()
            statusMessage = "已載入 \(local.count) 個 Mac 螢幕與 \(remoteMonitors.count) 個對方螢幕；拖曳後按套用"
            connectionMessage = statusMessage
        }
    }
}

extension AppState {
    func receiveProposal(_ edit: LayoutProposal) {
        guard allowWindowsModes, controlling, !switchingMode, edit.revision == layoutRevision,
            sentLayout == layout.baseline, layout.working == layout.baseline,
            var draft = (try? JSONDecoder().decode(Arrangement.self, from: Data(layout.baseline.utf8)))?.blocks,
            edit.positions.count == draft.count
        else { return }
        for i in draft.indices {
            let pair = edit.positions[i]
            guard pair.count == 2, pair.allSatisfy({ $0.magnitude <= 1_000_000 }) else { return }
            draft[i].x = pair[0]
            draft[i].y = pair[1]
        }
        guard let data = try? JSONEncoder().encode(Arrangement(blocks: draft)) else { return }
        let json = String(decoding: data, as: UTF8.self)
        if Self.validationError(json) == nil { layoutProposal = json }
    }
    func acceptProposal() {
        guard let draft = layoutProposal, allowWindowsModes, controlling, !switchingMode,
            sentLayout == layout.baseline, layout.working == layout.baseline, Self.validationError(draft) == nil
        else {
            layoutProposal = nil
            return
        }
        layout.working = draft
        reloadWorking()
        apply()
    }
}
