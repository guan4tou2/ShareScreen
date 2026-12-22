import AppKit

// Only count events delivered to this fixture. Never collect text or pointer coordinates.
let app = NSApplication.shared
app.setActivationPolicy(.accessory)
let window = NSWindow(contentRect: NSRect(x: 0, y: 0, width: 860, height: 510),
                      styleMask: [.titled, .closable], backing: .buffered, defer: false)
window.title = "ShareScreen QA · 滑鼠"
window.acceptsMouseMovedEvents = true
window.level = .floating
let label = NSTextField(labelWithString: "請在 Windows 控制區中央移動、點擊並上下捲動")
label.frame = NSRect(x: 0, y: 210, width: 860, height: 70)
label.alignment = .center
label.font = .systemFont(ofSize: 22)
window.contentView?.addSubview(label)
window.center()
app.activate(ignoringOtherApps: true)
window.makeKeyAndOrderFront(nil)
var moved = false, click = false, up = false, down = false
let monitor = NSEvent.addLocalMonitorForEvents(matching: [.mouseMoved, .leftMouseUp, .scrollWheel]) { e in
    guard e.window === window else { return e }
    if e.type == .mouseMoved { moved = true }
    if e.type == .leftMouseUp { click = true }
    if e.type == .scrollWheel {
        if e.scrollingDeltaY > 0 { up = true }
        if e.scrollingDeltaY < 0 { down = true }
    }
    let state = "move=\(moved) click=\(click) up=\(up) down=\(down)"
    if label.stringValue != state {
        label.stringValue = state
        print(state)
        fflush(stdout)
    }
    return e
}
Timer.scheduledTimer(withTimeInterval: 1, repeats: true) { _ in
    if moved && click && up && down { print("PASS mouse"); exit(0) }
    if !window.isVisible { exit(1) }
}
Timer.scheduledTimer(withTimeInterval: 150, repeats: false) { _ in exit(2) }
print("READY")
fflush(stdout)
app.run()
