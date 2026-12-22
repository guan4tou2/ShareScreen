import AppKit
// Only the paired desktop coordinator invokes this fixture.
guard CGPreflightPostEventAccess(), let action = CommandLine.arguments.last else { exit(2) }
let bounds = CGDisplayBounds(CGMainDisplayID())
let url = FileManager.default.homeDirectoryForCurrentUser.appendingPathComponent("Library/Application Support/ShareScreen/config-v1.json")
struct Block: Decodable { let x, y, width, height: Int }
struct Layout: Decodable { let blocks: [Block] }
let config = try JSONSerialization.jsonObject(with: Data(contentsOf:url)) as! [String:Any]
let data = try (config["layout"] as? String).map { Data($0.utf8) } ?? JSONSerialization.data(withJSONObject:config["layout"]!)
let blocks = try JSONDecoder().decode(Layout.self,from:data).blocks
let main = blocks.filter { $0.width == Int(bounds.width) && $0.height == Int(bounds.height) }
guard main.count == 1, let mac=main.first else { exit(5) }
let neighbors = blocks.filter {
    ($0.x+$0.width==mac.x || mac.x+mac.width==$0.x) && min($0.y+$0.height,mac.y+mac.height)>max($0.y,mac.y)
}
guard neighbors.count==1, let win=neighbors.first else { exit(6) }
let left = win.x < mac.x
let mid = CGFloat((max(mac.y,win.y)+min(mac.y+mac.height,win.y+win.height))/2-mac.y)
func move(_ x: CGFloat, _ dx: Int64) {
    guard let event = CGEvent(mouseEventSource: nil, mouseType: .mouseMoved,
        mouseCursorPosition: CGPoint(x: bounds.minX + x, y: mid), mouseButton: .left) else { exit(3) }
    event.setIntegerValueField(.mouseEventDeltaX, value: dx)
    event.setIntegerValueField(.mouseEventDeltaY, value: 0)
    event.post(tap: .cghidEventTap)
    usleep(45000)
}
switch action {
case "enter":
    for x in [80, 32, 8, 1, 1] { move(left ? CGFloat(x-1) : bounds.width - CGFloat(x), left ? -12 : 12) }
case "return":
    for _ in 0..<6 { move(left ? 120 : bounds.width - 120, left ? 30 : -30) }
case "edit", "zh", "toggle":
    // Standard Zhuyin: ㄓㄨㄥ (space) ㄨㄣˊ, then commit.
    let codes: [CGKeyCode] = action == "zh" ? [23,38,44,49,38,35,22,36] :
        action == "toggle" ? [56] : [0,11,8,123,7]
    for code in codes {
        for down in [true,false] {
            guard let e = CGEvent(keyboardEventSource: nil, virtualKey: code, keyDown: down) else { exit(3) }
            if code == 56 { e.type = .flagsChanged }
            e.flags = code == 56 && down ? .maskShift : []
            e.post(tap: .cghidEventTap)
            usleep(action == "zh" ? 65000 : 30000)
        }
    }
default: exit(4)
}
