import AppKit
import ImageIO
import ShareScreenFFI

/// Shows frames the controller sends to this Mac. A Windows controller shares a
/// screen into a normal window; a Mac controller extends its desktop, so the
/// frames cover this Mac's main display.
final class WindowsViewer {
    enum Presentation: Equatable {
        case window, fullScreen
        static func forController(platform: String?) -> Self { platform == "macos" ? .fullScreen : .window }
    }
    /// Set before the first frame; later changes apply to the next window.
    var presentation = Presentation.window
    private var bytes = [UInt8](repeating: 0, count: 6 * 1024 * 1024)
    private let avc = WindowsAVC()
    private var ack: UInt64 = 0
    private var window: NSWindow?
    private let view = NSImageView()
    /// Nobody uses this Mac's own input while it shows the other computer, so keep the display on.
    private var awake: NSObjectProtocol?
    func close() {
        if let awake { ProcessInfo.processInfo.endActivity(awake) }
        awake = nil
        window?.orderOut(nil)
        window = nil
        view.image = nil
        avc.reset()
        ack = 0
    }
    deinit { if let awake { ProcessInfo.processInfo.endActivity(awake) } }
    static func decode(_ data: Data) -> CGImage? {
        guard let src = CGImageSourceCreateWithData(data as CFData, nil),
            CGImageSourceGetType(src) as String? == "public.jpeg",
            CGImageSourceGetCount(src) == 1,
            let props = CGImageSourceCopyPropertiesAtIndex(src, 0, nil) as? [String: Any],
            props[kCGImagePropertyPixelWidth as String] as? Int == 1920,
            props[kCGImagePropertyPixelHeight as String] as? Int == 1080
        else { return nil }
        return CGImageSourceCreateImageAtIndex(src, 0, [kCGImageSourceShouldCacheImmediately: true] as CFDictionary)
    }
    func poll() -> Bool {
        if let window, !window.isVisible && !window.isMiniaturized { return false }
        let packet = bytes.withUnsafeMutableBufferPointer { ss_host_frame($0.baseAddress!, $0.count, ack) }
        if packet < 0 {
            if window != nil { close() }
            return true
        }
        if packet == 0 { return true }
        let size = Int(packet & 0xffffff)
        guard size <= bytes.count else { return false }
        let data = Data(bytes.prefix(size))
        let jpeg = data.starts(with: [255, 216, 255])
        guard let image = jpeg ? Self.decode(data) : avc.decode(data) else { return false }
        if window == nil {
            window = makeWindow(jpeg: jpeg)
            awake = ProcessInfo.processInfo.beginActivity(
                options: [.idleDisplaySleepDisabled, .userInitiated], reason: "ShareScreen shows the other computer")
        }
        view.image = NSImage(cgImage: image, size: .zero)
        view.displayIfNeeded()
        ack = UInt64(packet) >> 24
        return true
    }

    private func makeWindow(jpeg: Bool) -> NSWindow {
        view.imageScaling = .scaleProportionallyUpOrDown
        if presentation == .fullScreen, let screen = Self.mainScreen() {
            // Borderless above the menu bar on the advertised main display. Ctrl＋Option＋Escape
            // or the controller stopping the stream closes it.
            let w = NSWindow(
                contentRect: screen.frame, styleMask: [.borderless], backing: .buffered, defer: false, screen: screen)
            w.isReleasedWhenClosed = false
            w.title = WorkspaceUI.macMode
            w.backgroundColor = .black
            w.hasShadow = false
            w.level = NSWindow.Level(rawValue: NSWindow.Level.mainMenu.rawValue + 1)
            w.collectionBehavior = [.canJoinAllSpaces, .stationary, .fullScreenAuxiliary, .ignoresCycle]
            w.contentView = view
            w.setFrame(screen.frame, display: true)
            w.orderFrontRegardless()
            return w
        }
        let w = NSWindow(
            contentRect: NSRect(x: 0, y: 0, width: 960, height: 540),
            styleMask: [.titled, .closable, .resizable, .miniaturizable], backing: .buffered, defer: false)
        w.isReleasedWhenClosed = false
        w.title = jpeg ? "分享畫面，JPEG" : "分享畫面，H.264"
        w.backgroundColor = .black
        w.contentView = view
        w.center()
        w.makeKeyAndOrderFront(nil)
        return w
    }

    /// The screen whose size the receiver advertised (CGMainDisplayID).
    private static func mainScreen() -> NSScreen? {
        let key = NSDeviceDescriptionKey("NSScreenNumber")
        return NSScreen.screens.first { ($0.deviceDescription[key] as? NSNumber)?.uint32Value == CGMainDisplayID() }
            ?? NSScreen.main
    }
}
