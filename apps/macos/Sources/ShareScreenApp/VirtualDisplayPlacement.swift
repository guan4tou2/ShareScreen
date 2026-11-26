import CoreGraphics
import Foundation

/// Where macOS should put the virtual display so that its native arrangement
/// agrees with the saved logical arrangement.
///
/// macOS does not keep displays apart: a display placed far away is pulled back
/// until it touches another one. If that native edge is not a passage in the
/// logical arrangement, the cursor still slips across it natively. The
/// 2026-11-26 hardware trace shows the extension placed at the Mac's right edge
/// while the arrangement had it above, and the cursor leaking across that edge
/// on every push.
enum VirtualDisplayPlacement {
    struct MacDisplay {
        /// The display's block in the applied logical arrangement.
        let block: AppState.Block
        /// Its native Quartz bounds.
        let native: CGRect
    }

    /// Native origin that puts the virtual display on the same side of a Mac
    /// display, with the same offset, as the receiver block has in the logical
    /// arrangement. Returns nil when the receiver touches no Mac display or the
    /// result would overlap one.
    static func alignedOrigin(receiver: AppState.Block, macs: [MacDisplay], size: CGSize) -> CGPoint? {
        guard size.width > 0, size.height > 0 else { return nil }
        for mac in macs where mac.block.width > 0 && mac.block.height > 0 {
            let scaleX = mac.native.width / Double(mac.block.width)
            let scaleY = mac.native.height / Double(mac.block.height)
            let overlapsX =
                min(receiver.x + receiver.width, mac.block.x + mac.block.width) > max(receiver.x, mac.block.x)
            let overlapsY =
                min(receiver.y + receiver.height, mac.block.y + mac.block.height) > max(receiver.y, mac.block.y)
            let alongX = mac.native.minX + Double(receiver.x - mac.block.x) * scaleX
            let alongY = mac.native.minY + Double(receiver.y - mac.block.y) * scaleY
            var origin: CGPoint?
            if overlapsX && receiver.y + receiver.height == mac.block.y {
                origin = CGPoint(x: alongX, y: mac.native.minY - size.height)
            } else if overlapsX && mac.block.y + mac.block.height == receiver.y {
                origin = CGPoint(x: alongX, y: mac.native.maxY)
            } else if overlapsY && receiver.x + receiver.width == mac.block.x {
                origin = CGPoint(x: mac.native.minX - size.width, y: alongY)
            } else if overlapsY && mac.block.x + mac.block.width == receiver.x {
                origin = CGPoint(x: mac.native.maxX, y: alongY)
            }
            guard let origin else { continue }
            let rounded = CGPoint(x: origin.x.rounded(), y: origin.y.rounded())
            guard rounded.x.isFinite, rounded.y.isFinite, abs(rounded.x) < 1_000_000, abs(rounded.y) < 1_000_000
            else { continue }
            let frame = CGRect(origin: rounded, size: size)
            // The native edge must really be shared, and no Mac display may be covered.
            let shared = macs.contains { touches(frame, $0.native) }
            let covered = macs.contains { overlapArea(frame, $0.native) > 0 }
            if shared && !covered { return rounded }
        }
        return nil
    }

    /// A position that meets the existing displays only at one corner, so no
    /// native edge is shared. Used when the receiver touches no Mac display in
    /// the logical arrangement (for example when a Windows screen lies between).
    static func detachedOrigin(existing: [CGRect]) -> CGPoint? {
        guard let right = existing.map(\.maxX).max(), let bottom = existing.map(\.maxY).max(),
            right.isFinite, bottom.isFinite, right < 1_000_000, bottom < 1_000_000
        else { return nil }
        return CGPoint(x: right.rounded(), y: bottom.rounded())
    }

    private static func overlapArea(_ a: CGRect, _ b: CGRect) -> Double {
        let overlap = a.intersection(b)
        return overlap.isNull ? 0 : overlap.width * overlap.height
    }

    /// Two rectangles share an edge segment of positive length.
    private static func touches(_ a: CGRect, _ b: CGRect) -> Bool {
        let horizontal = min(a.maxX, b.maxX) - max(a.minX, b.minX)
        let vertical = min(a.maxY, b.maxY) - max(a.minY, b.minY)
        return (horizontal > 0 && (a.maxY == b.minY || b.maxY == a.minY))
            || (vertical > 0 && (a.maxX == b.minX || b.maxX == a.minX))
    }
}
