import Foundation

enum ArrangementGaps {
    struct Gap: Identifiable {
        let id: String, firstID: String, secondID: String, movingID: String
        let distance: Int64, dx: Int64, dy: Int64
    }
    /// Hints only: the core still validates every resulting position and route.
    static func nearby(_ blocks: [AppState.Block], anchor: String?, radius: Double = 64) -> [Gap] {
        var result: [Gap] = []
        for i in blocks.indices {
            for j in blocks.indices where j > i {
                let a = blocks[i]
                let b = blocks[j]
                guard a.width > 0, a.height > 0, b.width > 0, b.height > 0 else { continue }
                let ax = Double(a.x)
                let ay = Double(a.y)
                let bx = Double(b.x)
                let by = Double(b.y)
                let ar = ax + Double(a.width)
                let ab = ay + Double(a.height)
                let br = bx + Double(b.width)
                let bb = by + Double(b.height)
                var dx = 0.0
                var dy = 0.0
                if max(ay, by) < min(ab, bb) {
                    if bx > ar && bx - ar <= radius {
                        dx = ar - bx
                    } else if ax > br && ax - br <= radius {
                        dx = ax - br
                    }
                }
                if max(ax, bx) < min(ar, br) {
                    if by > ab && by - ab <= radius {
                        dy = ab - by
                    } else if ay > bb && ay - bb <= radius {
                        dy = ay - bb
                    }
                }
                let distance = abs(dx) + abs(dy)
                guard distance > 0, distance <= 64 else { continue }
                let moveFirst = b.id == anchor
                result.append(
                    Gap(
                        id: "\(i)-\(j)", firstID: a.id, secondID: b.id, movingID: moveFirst ? a.id : b.id,
                        distance: Int64(distance), dx: Int64(moveFirst ? -dx : dx), dy: Int64(moveFirst ? -dy : dy)))
            }
        }
        return result
    }
    /// Where the two screens of a gap come closest, in arrangement points: the middle of the
    /// space between their facing edges (or of their overlap along an axis).
    static func midpoint(_ gap: Gap, in blocks: [AppState.Block]) -> CGPoint? {
        guard let a = blocks.first(where: { $0.id == gap.firstID }),
            let b = blocks.first(where: { $0.id == gap.secondID })
        else { return nil }
        func middle(_ aStart: Int64, _ aEnd: Int64, _ bStart: Int64, _ bEnd: Int64) -> Double {
            if aEnd <= bStart { return Double(aEnd + bStart) / 2 }
            if bEnd <= aStart { return Double(bEnd + aStart) / 2 }
            return Double(max(aStart, bStart) + min(aEnd, bEnd)) / 2
        }
        return CGPoint(
            x: middle(a.x, a.x + a.width, b.x, b.x + b.width), y: middle(a.y, a.y + a.height, b.y, b.y + b.height))
    }
}
