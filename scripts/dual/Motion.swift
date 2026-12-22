import AppKit
import QuartzCore

let app = NSApplication.shared
app.setActivationPolicy(.accessory)
guard let screen = NSScreen.screens.first(where: { $0.localizedName.contains("ShareScreen") }) else {
    print("no virtual screen")
    exit(2)
}
let duration = Double(CommandLine.arguments.dropFirst().first ?? "11") ?? 11
let win = NSWindow(contentRect: NSRect(x: screen.frame.midX - 350, y: screen.frame.midY - 225,
                                      width: 700, height: 450),
                   styleMask: .borderless, backing: .buffered, defer: false)
let view = NSView(frame: NSRect(x: 0, y: 0, width: 700, height: 450))
view.wantsLayer = true
win.contentView = view
win.ignoresMouseEvents = true
win.level = .floating
win.orderFrontRegardless()
// Animate one rasterized text surface on the compositor's refresh clock.
let surface = CALayer()
surface.frame = CGRect(x: 0, y: 0, width: 700, height: 1008)
let page = NSImage(size: surface.bounds.size, flipped: false) { bounds in
    NSColor.black.setFill()
    bounds.fill()
    for i in 0..<42 {
        let line = "ShareScreen     捲動測試     SCROLL      0123456789     /     " + String(i % 21)
        (line as NSString).draw(at: NSPoint(x: 30, y: i * 24), withAttributes: [
            .foregroundColor: NSColor.white, .font: NSFont.monospacedSystemFont(ofSize: 16, weight: .medium)])
    }
    return true
}
surface.contents = page.cgImage(forProposedRect: nil, context: nil, hints: nil)
view.layer?.addSublayer(surface)
let scroll = CABasicAnimation(keyPath: "transform.translation.y")
scroll.fromValue = 0
scroll.toValue = -504
scroll.duration = 504.0 / 300.0
scroll.repeatCount = .infinity
scroll.timingFunction = CAMediaTimingFunction(name: .linear)
surface.add(scroll, forKey: "scroll")
DispatchQueue.main.asyncAfter(deadline: .now() + duration) { exit(0) }
app.run()
