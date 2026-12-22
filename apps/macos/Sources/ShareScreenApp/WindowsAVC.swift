import CoreImage
import VideoToolbox

/// One synchronous, no-reordering decoder for the explicitly selected Windows output.
final class WindowsAVC {
    private var decoder: VTDecompressionSession?
    private var format: CMVideoFormatDescription?
    private let context = CIContext()
    deinit { reset() }
    func reset() {
        if let decoder { VTDecompressionSessionInvalidate(decoder) }
        decoder = nil
        format = nil
    }
    static func units(_ data: Data) -> [Data]? {
        let bytes = Array(data)
        guard bytes.count >= 5, bytes.count <= 6 * 1024 * 1024 else { return nil }
        var result = [Data]()
        var i = 0
        var start = 0
        while i + 3 <= bytes.count {
            if bytes[i] == 0 && bytes[i + 1] == 0 && bytes[i + 2] == 1 {
                let end = i > 0 && bytes[i - 1] == 0 ? i - 1 : i
                guard result.count < 256 else { return nil }
                if start > 0 {
                    guard end > start else { return nil }
                    result.append(Data(bytes[start..<end]))
                } else if end != 0 {
                    return nil
                }
                i += 3
                start = i
            } else {
                i += 1
            }
        }
        guard start > 0, start < bytes.count else { return nil }
        result.append(Data(bytes[start...]))
        return result
    }
    private func setup(_ sps: Data, _ pps: Data) -> Bool {
        reset()
        let sizes = [sps.count, pps.count]
        let status = sps.withUnsafeBytes { (s: UnsafeRawBufferPointer) in
            pps.withUnsafeBytes { (p: UnsafeRawBufferPointer) in
                CMVideoFormatDescriptionCreateFromH264ParameterSets(
                    allocator: kCFAllocatorDefault, parameterSetCount: 2,
                    parameterSetPointers: [
                        s.bindMemory(to: UInt8.self).baseAddress!, p.bindMemory(to: UInt8.self).baseAddress!,
                    ], parameterSetSizes: sizes, nalUnitHeaderLength: 4, formatDescriptionOut: &format)
            }
        }
        guard status == noErr, let format else { return false }
        let size = CMVideoFormatDescriptionGetDimensions(format)
        guard size.width == 1920, size.height == 1080 else { return false }
        return VTDecompressionSessionCreate(
            allocator: nil, formatDescription: format, decoderSpecification: nil, imageBufferAttributes: nil,
            outputCallback: nil, decompressionSessionOut: &decoder) == noErr
    }
    private final class Frame: @unchecked Sendable { var image: CVPixelBuffer? }
    func decode(_ data: Data) -> CGImage? {
        guard let units = Self.units(data) else { return nil }
        if let sps = units.first(where: { $0[0] & 31 == 7 }), let pps = units.first(where: { $0[0] & 31 == 8 }) {
            guard setup(sps, pps) else { return nil }
        }
        guard let decoder, let format else { return nil }
        var payload = Data()
        for unit in units where [1, 5].contains(unit[0] & 31) {
            var length = UInt32(unit.count).bigEndian
            withUnsafeBytes(of: &length) { payload.append(contentsOf: $0) }
            payload.append(unit)
        }
        var block: CMBlockBuffer?
        var sample: CMSampleBuffer?
        var count = payload.count
        guard count > 0,
            CMBlockBufferCreateWithMemoryBlock(
                allocator: nil, memoryBlock: nil, blockLength: count, blockAllocator: nil, customBlockSource: nil,
                offsetToData: 0, dataLength: count, flags: 0, blockBufferOut: &block) == noErr, let block,
            payload.withUnsafeBytes({
                CMBlockBufferReplaceDataBytes(
                    with: $0.baseAddress!, blockBuffer: block, offsetIntoDestination: 0, dataLength: count)
            }) == noErr,
            CMSampleBufferCreateReady(
                allocator: nil, dataBuffer: block, formatDescription: format, sampleCount: 1, sampleTimingEntryCount: 0,
                sampleTimingArray: nil, sampleSizeEntryCount: 1, sampleSizeArray: &count, sampleBufferOut: &sample)
                == noErr, let sample
        else { return nil }
        let frame = Frame()
        let code = VTDecompressionSessionDecodeFrame(decoder, sampleBuffer: sample, flags: [], infoFlagsOut: nil) {
            status, _, image, _, _ in
            if status == noErr { frame.image = image }
        }
        guard code == noErr, let image = frame.image else { return nil }
        let input = CIImage(cvPixelBuffer: image)
        return context.createCGImage(input, from: input.extent)
    }
}
