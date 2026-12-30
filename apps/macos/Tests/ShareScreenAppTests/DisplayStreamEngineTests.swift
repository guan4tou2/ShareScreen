import CoreMedia
import XCTest

@testable import ShareScreenApp

/// The one-copy Annex B conversion must give the same bytes as the four-copy version it replaced.
final class DisplayStreamEngineTests: XCTestCase {
    /// The 0.14 implementation, kept as the reference.
    private func reference(_ avcc: Data) -> Data? {
        let bytes = [UInt8](avcc)
        var offset = 0
        var result = Data()
        while offset < bytes.count {
            guard bytes.count - offset >= 4 else { return nil }
            let size =
                Int(bytes[offset]) << 24 | Int(bytes[offset + 1]) << 16 | Int(bytes[offset + 2]) << 8
                | Int(bytes[offset + 3])
            offset += 4
            guard size > 0, size <= bytes.count - offset else { return nil }
            result.append(contentsOf: [0, 0, 0, 1])
            result.append(contentsOf: bytes[offset..<offset + size])
            offset += size
        }
        return result.isEmpty ? nil : result
    }
    private func avcc(_ units: [[UInt8]]) -> Data {
        var data = Data()
        for unit in units {
            let n = UInt32(unit.count).bigEndian
            withUnsafeBytes(of: n) { data.append(contentsOf: $0) }
            data.append(contentsOf: unit)
        }
        return data
    }
    private func blockBuffer(_ parts: [Data]) throws -> CMBlockBuffer {
        var buffer: CMBlockBuffer?
        XCTAssertEqual(
            CMBlockBufferCreateEmpty(allocator: nil, capacity: 0, flags: 0, blockBufferOut: &buffer), noErr)
        let block = try XCTUnwrap(buffer)
        for part in parts {
            let memory = UnsafeMutableRawPointer.allocate(byteCount: part.count, alignment: 1)
            part.copyBytes(to: memory.assumingMemoryBound(to: UInt8.self), count: part.count)
            XCTAssertEqual(
                CMBlockBufferAppendMemoryBlock(
                    block, memoryBlock: memory, length: part.count, blockAllocator: kCFAllocatorDefault,
                    customBlockSource: nil, offsetToData: 0, dataLength: part.count, flags: 0), noErr)
        }
        return block
    }

    func testMatchesTheReferenceForManyNALsAndRandomInput() {
        let units: [[UInt8]] = [[0x67, 1, 2], [0x68, 3], Array(repeating: 0x65, count: 70_000), [6]]
        let valid = avcc(units)
        XCTAssertEqual(DisplayStreamEngine.annexB(valid), reference(valid))
        XCTAssertEqual(DisplayStreamEngine.annexB(valid)?.count, valid.count)
        var generator = SystemRandomNumberGenerator()
        for _ in 0..<500 {
            let count = Int.random(in: 0...40, using: &generator)
            var bytes = (0..<count).map { _ in UInt8.random(in: 0...255, using: &generator) }
            // Small lengths so some random inputs are valid.
            if count >= 4 && Bool.random(using: &generator) {
                bytes[0] = 0
                bytes[1] = 0
                bytes[2] = 0
                bytes[3] = UInt8(min(count - 4, Int(bytes[3] % 8)))
            }
            let input = Data(bytes)
            XCTAssertEqual(DisplayStreamEngine.annexB(input), reference(input), "\(bytes)")
        }
    }
    func testRejectsZeroOverlongAndCutShortLengths() {
        for bad in [
            Data(), Data([0, 0, 0, 0]), Data([0, 0, 0, 10, 0x65]), Data([0, 0, 0, 1, 0x65, 0, 0]),
            Data([0xFF, 0xFF, 0xFF, 0xFF, 1]), avcc([[1]]) + Data([0, 0, 0]),
        ] {
            XCTAssertNil(DisplayStreamEngine.annexB(bad), "\([UInt8](bad))")
        }
    }
    func testBlockBuffersAppendAfterParameterSetsAndRestoreOnFailure() throws {
        let units: [[UInt8]] = [[0x65, 9, 8, 7], [0x41, 1], [0x01]]
        let payload = avcc(units)
        let expected = try XCTUnwrap(reference(payload))
        let header = Data([0, 0, 0, 1, 0x67, 0x42])
        // One memory block: read in place.
        var annex = header
        let whole = try blockBuffer([payload])
        XCTAssertTrue(DisplayStreamEngine.appendAnnexB(from: whole, length: payload.count, to: &annex))
        XCTAssertEqual(annex, header + expected)
        // Split across blocks, even inside a length: gathered once.
        annex = header
        let split = try blockBuffer([payload.prefix(2), payload.dropFirst(2).prefix(5), payload.dropFirst(7)])
        XCTAssertTrue(DisplayStreamEngine.appendAnnexB(from: split, length: payload.count, to: &annex))
        XCTAssertEqual(annex, header + expected)
        // A bad length leaves what was there before.
        for parts in [[Data([0, 0, 0, 9, 1])], [Data([0, 0]), Data([0, 9, 1])]] {
            annex = header
            let broken = try blockBuffer(parts)
            let length = parts.reduce(0) { $0 + $1.count }
            XCTAssertFalse(DisplayStreamEngine.appendAnnexB(from: broken, length: length, to: &annex))
            XCTAssertEqual(annex, header)
        }
    }
    func testThePeakRateIsOneAndAHalfTimesTheAverageOverOneSecond() throws {
        let limits = try XCTUnwrap(DisplayStreamEngine.dataRateLimits(bitrate: 16_000_000) as? [NSNumber])
        XCTAssertEqual(limits.map(\.doubleValue), [3_000_000, 1])
    }
}
