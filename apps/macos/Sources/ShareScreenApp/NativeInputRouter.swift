import Foundation

@_silgen_name("ss_input_router_create")
private func ss_input_router_create(_ layout: UnsafePointer<CChar>) -> UnsafeMutableRawPointer?
@_silgen_name("ss_input_router_step")
private func ss_input_router_step(
    _ handle: UnsafeRawPointer, _ x: Int64, _ y: Int64, _ dx: Int64, _ dy: Int64, _ output: UnsafeMutablePointer<Int64>,
    _ count: Int
) -> Int32
@_silgen_name("ss_input_router_free")
private func ss_input_router_free(_ handle: UnsafeMutableRawPointer)

/// Main-loop-owned router, prepared once per immutable applied arrangement.
final class NativeInputRouter {
    struct Step: Equatable {
        let id: String
        let x: Int64, y: Int64, localX: Int64, localY: Int64
    }
    private let handle: UnsafeMutableRawPointer
    private let ids: [String]
    private var output = [Int64](repeating: 0, count: 5)
    init(layout: String, ids: [String]) throws {
        struct LayoutIDs: Decodable {
            struct Block: Decodable { let id: String }
            let blocks: [Block]
        }
        guard let parsed = try? JSONDecoder().decode(LayoutIDs.self, from: Data(layout.utf8)),
            parsed.blocks.map(\.id) == ids
        else {
            throw RemoteInputController.ControlError.message("游標排列與螢幕識別不一致，請重新套用")
        }
        guard let handle = layout.withCString({ ss_input_router_create($0) }) else {
            throw RemoteInputController.ControlError.message("無法準備游標排列，請重新載入並套用")
        }
        self.handle = handle
        self.ids = ids
    }
    deinit { ss_input_router_free(handle) }
    func step(x: Int64, y: Int64, dx: Int64, dy: Int64) -> Step? {
        guard
            output.withUnsafeMutableBufferPointer({ buffer in
                ss_input_router_step(handle, x, y, dx, dy, buffer.baseAddress!, buffer.count)
            }) == 1, output[0] >= 0, output[0] < ids.count
        else { return nil }
        return Step(id: ids[Int(output[0])], x: output[1], y: output[2], localX: output[3], localY: output[4])
    }
}
