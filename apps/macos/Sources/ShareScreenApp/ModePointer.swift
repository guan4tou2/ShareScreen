import Foundation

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
