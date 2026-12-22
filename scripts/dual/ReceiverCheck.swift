import AppKit
import Carbon

// Standalone fixture. Never observe keys outside this window or record entered text.
let automated = CommandLine.arguments.contains("--automated")
let app = NSApplication.shared
app.setActivationPolicy(.accessory)
let window = NSWindow(
    contentRect: NSRect(x: 0, y: 0, width: 560, height: 218),
    styleMask: [.titled, .closable], backing: .buffered, defer: false)
window.isReleasedWhenClosed = false
window.title = "ShareScreen QA"
let label = NSTextField(labelWithString: "")
label.frame = NSRect(x: 16, y: 146, width: 530, height: 50)
let field = NSTextField(frame: NSRect(x: 20, y: 70, width: 520, height: 64))
field.font = .systemFont(ofSize: 30)
window.contentView?.addSubview(label)
window.contentView?.addSubview(field)
let abc = "com.apple.keylayout.ABC"
let zh = "com.apple.inputmethod.TCIM.Zhuyin"
func source() -> String {
    guard let s = TISCopyCurrentKeyboardInputSource()?.takeRetainedValue(),
        let p = TISGetInputSourceProperty(s, kTISPropertyInputSourceID)
    else { return "" }
    return Unmanaged<CFString>.fromOpaque(p).takeUnretainedValue() as String
}
func report(_ line: String) {
    print(line)
    fflush(stdout)
}
let steps = [
    "點擊框內", "切到 ABC，輸入 abc、左方向鍵、x", "單按 Shift 切到注音",
    "單按 Shift 切回 ABC", "單按 Caps Lock 切到注音", "單按 Caps Lock 切回 ABC", "按 Shift＋D，確認大寫",
]
let ids = ["click", "edit", "shift_zh", "shift_abc", "caps_zh", "caps_abc", "shift_chord"]
label.stringValue = steps[0]
var stage = 0
var clicked = false
var ended = false
func finish(_ result: String) {
    guard !ended else { return }
    ended = true
    report(result)
    if automated { exit(stage == steps.count ? 0 : 1) }
    app.stop(nil)
}
NSEvent.addLocalMonitorForEvents(matching: .leftMouseDown) { event in
    if event.window === window && field.frame.contains(event.locationInWindow) { clicked = true }
    return event
}
window.setFrameOrigin(NSPoint(x: NSScreen.screens[0].frame.midX - 280, y: NSScreen.screens[0].frame.midY - 119))
window.makeKeyAndOrderFront(nil)
app.activate(ignoringOtherApps: true)
// Allow time to coordinate the two desktops before starting the input test.
var deadline = ProcessInfo.processInfo.systemUptime + 600
var lastStatus = ""
Timer.scheduledTimer(withTimeInterval: 0.1, repeats: true) { timer in
    guard !ended else {
        timer.invalidate()
        return
    }
    if !window.isVisible || ProcessInfo.processInfo.systemUptime > deadline {
        finish("INCOMPLETE " + ids[stage])
        return
    }
    guard window.isKeyWindow && app.isActive else {
        if automated && !lastStatus.isEmpty { finish("FOCUS_LOST") }
        return
    }
    let mode = source()
    if automated {
        let name = mode == abc ? "ABC" : mode == zh ? "ZH" : "OTHER"
        let state = "STATE " + ids[stage] + " " + name
        if state != lastStatus { report(state); lastStatus = state }
        if stage > 0 && field.currentEditor() == nil { finish("EDITOR_LOST") }
    }
    if !clicked || field.currentEditor() == nil {
        window.title = "ShareScreen QA · click · " + (mode == abc ? "ABC" : mode == zh ? "注音" : "其他")
        return
    }
    let ok = [
        clicked, field.stringValue == "abxc" && mode == abc, mode == zh, mode == abc, mode == zh, mode == abc,
        field.stringValue == "abxDc" && mode == abc,
    ]
    if ok[stage] {
        if stage == 0 { deadline = ProcessInfo.processInfo.systemUptime + 240 }
        report("PASS " + ids[stage])
        stage += 1
        if stage == steps.count {
            finish("PASS all")
            return
        }
    }
    label.stringValue = steps[stage]
    window.title = "ShareScreen QA · " + ids[stage] + " · " + (mode == abc ? "ABC" : mode == zh ? "注音" : "其他")
}
app.run()
exit(stage == steps.count ? 0 : 1)
