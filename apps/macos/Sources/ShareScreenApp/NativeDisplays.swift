import AppKit
import ColorSync
import CoreGraphics

/// Read-only inventory; IDs used for routing remain separate from presentation names.
struct NativeDisplay {
    let block: AppState.Block
    let displayID: CGDirectDisplayID
    let bounds: CGRect
    let stableID: String?
    var primary: Bool { displayID == CGMainDisplayID() }
    static func read() -> [NativeDisplay] {
        NSScreen.screens.compactMap { screen in
            guard let number = screen.deviceDescription[NSDeviceDescriptionKey("NSScreenNumber")] as? NSNumber else {
                return nil
            }
            let id = CGDirectDisplayID(number.uint32Value)
            guard CGDisplayIsActive(id) != 0, CGDisplayMirrorsDisplay(id) == kCGNullDirectDisplay else { return nil }
            let bounds = CGDisplayBounds(id)
            guard bounds.width > 0, bounds.height > 0 else { return nil }
            let uuid = CGDisplayCreateUUIDFromDisplayID(id)?.takeRetainedValue()
            let stable = uuid.map { CFUUIDCreateString(nil, $0) as String }
            let scale = UInt32(max(50, min(400, (Double(CGDisplayPixelsWide(id)) / bounds.width * 100).rounded())))
            let name = CGDisplayIsBuiltin(id) != 0 ? "CGDisplay#\(id)" : screen.localizedName
            return NativeDisplay(
                block: AppState.Block(
                    id: "cg-\(id)-\(CGDisplayModelNumber(id))", name: name,
                    x: Int64(bounds.minX), y: Int64(bounds.minY), width: Int64(bounds.width),
                    height: Int64(bounds.height), ppi: scale, dell: false),
                displayID: id, bounds: bounds, stableID: stable)
        }.sorted { a, b in a.primary != b.primary ? a.primary : a.block.id < b.block.id }
    }
}
