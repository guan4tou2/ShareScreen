import Foundation

/// Side of the Windows display, in its physical pixels. The target uses layout coordinates.
struct DeskEdge {
    let source: String
    let target: AppState.Block
    let side: Int
    let start, end, lo, hi: Int64
    var wire: [Any] { [source, side, start, end] }

    static func edges(_ blocks: [AppState.Block], monitors: [String: RemoteMonitor], surfaces: Set<String>) -> [Self] {
        var result = [Self]()
        for w in blocks {
            guard let screen = monitors[w.id] else { continue }
            for m in blocks where surfaces.contains(m.id) {
                let side: Int
                if w.x == m.x + m.width {
                    side = 0
                } else if w.x + w.width == m.x {
                    side = 1
                } else if w.y == m.y + m.height {
                    side = 2
                } else if w.y + w.height == m.y {
                    side = 3
                } else {
                    continue
                }
                let vertical = side < 2
                let origin = vertical ? w.y : w.x
                let length = vertical ? w.height : w.width
                let pixels = vertical ? screen.height : screen.width
                let lo = max(origin, vertical ? m.y : m.x)
                let hi = min(origin + length, vertical ? m.y + m.height : m.x + m.width)
                guard lo < hi, length > 0, pixels > 0 else { continue }
                let start = (lo - origin) * pixels / length
                let end = (hi - origin) * pixels / length
                if start < end {
                    result.append(Self(source: w.id, target: m, side: side, start: start, end: end, lo: lo, hi: hi))
                }
            }
        }
        return result
    }

    func entry(_ pixel: Int64) -> CGPoint? {
        guard (start..<end).contains(pixel) else { return nil }
        let axis = lo + (pixel - start) * (hi - lo) / (end - start)
        let xInset = min(6, (target.width - 1) / 2)
        let yInset = min(6, (target.height - 1) / 2)
        let x = side < 2 ? (side == 0 ? target.x + target.width - 1 - xInset : target.x + xInset) : axis
        let y = side >= 2 ? (side == 2 ? target.y + target.height - 1 - yInset : target.y + yInset) : axis
        return CGPoint(x: Double(x), y: Double(y))
    }
}

/// A stable display ID plus layout position survives a change of display owner.
struct ModePointer {
    let id: String
    let position: CGPoint
    let peer: String
    let layout: String

    static func capture(
        blocks: [AppState.Block], surfaces: [String: CGRect], remote: Bool, location: CGPoint, peer: String,
        layout: String
    ) -> Self? {
        guard location.x.isFinite, location.y.isFinite else { return nil }
        for b in blocks {
            if let rect = surfaces[b.id] {
                if !remote && rect.contains(location) {
                    return Self(
                        id: b.id, position: NativeSurfaceMapping.logicalPoint(location, block: b, bounds: rect),
                        peer: peer, layout: layout)
                }
            } else if remote
                && CGRect(x: Double(b.x), y: Double(b.y), width: Double(b.width), height: Double(b.height)).contains(
                    location)
            {
                return Self(id: b.id, position: location, peer: peer, layout: layout)
            }
        }
        return nil
    }
}
