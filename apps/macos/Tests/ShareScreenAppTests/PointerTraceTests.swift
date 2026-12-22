import XCTest

@testable import ShareScreenApp

/// Pure routing, trace recording and replay. No CGEvent, tap or cursor calls.
final class PointerTraceTests: XCTestCase {
    // Saved arrangement from the 2026-10-30 run: Windows left of the Mac, extension above both.
    private let blocks: [AppState.Block] = [
        .init(id: "main", name: "Mac", x: 4463, y: 0, width: 1800, height: 1125, ppi: 100, dell: false),
        .init(id: "win", name: "Windows", x: 2927, y: 0, width: 1536, height: 864, ppi: 125, dell: false),
        .init(id: "extension", name: "Extension", x: 3507, y: -1080, width: 1920, height: 1080, ppi: 100, dell: true),
    ]
    private let surfaces: [String: CGRect] = [
        "main": CGRect(x: 0, y: 0, width: 1800, height: 1125),
        "extension": CGRect(x: 5896, y: 0, width: 1920, height: 1080),
    ]
    private let monitor = RemoteMonitor(id: "win", name: "Windows", x: 0, y: 0, width: 1920, height: 1080, scale: 125)

    private func layout() throws -> String {
        let data = try JSONSerialization.data(withJSONObject: [
            "blocks": blocks.map {
                [
                    "id": $0.id, "name": $0.name, "x": $0.x, "y": $0.y, "width": $0.width, "height": $0.height,
                    "ppi": $0.ppi, "dell": $0.dell,
                ] as [String: Any]
            }
        ])
        return String(decoding: data, as: UTF8.self)
    }

    private var geometry: PointerRouter.Geometry {
        PointerRouter.Geometry(local: blocks[0], blocks: blocks, surfaces: surfaces, monitors: ["win": monitor])
    }

    private func sample(
        _ x: Double, _ y: Double, dx: Int64 = 0, dy: Int64 = 0, at time: UInt64 = 1,
        kind: PointerSample.Kind = .move, leftHeld: Bool = false
    ) -> PointerSample {
        PointerSample(kind: kind, timestamp: time, x: x, y: y, dx: dx, dy: dy, leftHeld: leftHeld)
    }

    /// Runs samples through the router the way the controller does and records them.
    private func record(_ samples: [PointerSample]) throws -> PointerTrace {
        let router = try NativeInputRouter(layout: try layout(), ids: blocks.map(\.id))
        let recorder = PointerTraceRecorder()
        var state = PointerRouter.State(point: .zero, remote: false, surfaceID: nil)
        var scale = InputMotionScale()
        recorder.append(
            PointerTraceEntry(
                event: .start, state: state, layout: try layout(), localID: "main",
                blocks: blocks, surfaces: surfaces, monitors: [monitor], gain: 1.5))
        for sample in samples {
            let before = state
            let outcome = PointerRouter.step(sample, state: &state, geometry: geometry, scale: &scale, gain: 1.5) {
                router.step(x: $0, y: $1, dx: $2, dy: $3)
            }
            var entry = PointerTraceEntry(event: .motion, sample: sample, state: before, decision: outcome.decision)
            switch outcome.decision {
            case .windows(_, _, _, let entering):
                if entering { scale.reset() }
            case .mac(_, let warp, let returning, _):
                if returning { scale.reset() }
                if warp != nil { entry.positionedAt = sample.timestamp }
            default:
                break
            }
            recorder.append(entry)
        }
        return PointerTrace(appVersion: "test", entries: recorder.entries)
    }

    private func decisions(_ trace: PointerTrace) -> [PointerDecision] {
        trace.entries.compactMap { $0.event == .motion ? $0.decision : nil }
    }

    func testInteriorMotionStaysNativeWithoutWarp() throws {
        let trace = try record([sample(900, 500, dx: 3, dy: -2)])
        XCTAssertEqual(decisions(trace), [.mac(surface: "main", warp: nil, returning: false, consume: false)])
    }

    func testSharedUpperEdgeWarpsIntoExtensionAndConsumesTheMove() throws {
        let trace = try record([sample(700, 0, dy: -5)])
        XCTAssertEqual(
            decisions(trace),
            [
                .mac(surface: "extension", warp: CGPoint(x: 7552, y: 1075), returning: false, consume: true)
            ])
    }

    func testWindowDragIntoExtensionKeepsTheEventForMacOS() throws {
        let trace = try record([sample(700, 0, dy: -5, kind: .leftDrag, leftHeld: true)])
        guard case .mac("extension", .some, false, false) = try XCTUnwrap(decisions(trace).first) else {
            return XCTFail("drag must warp into the extension without consuming the event")
        }
    }

    func testLeftEdgeEntersWindowsThenReturnsToMac() throws {
        let trace = try record([
            sample(0, 400, dx: -6, at: 10),
            sample(0, 400, dx: -20, at: 20),
            sample(0, 400, dx: 400, at: 30),
        ])
        let result = decisions(trace)
        XCTAssertEqual(result.count, 3)
        guard case .windows("win", _, _, true) = result[0] else { return XCTFail("first move must enter Windows") }
        guard case .windows("win", _, _, false) = result[1] else { return XCTFail("second move stays on Windows") }
        guard case .mac("main", .some, true, true) = result[2] else {
            return XCTFail("third move must return to the Mac")
        }
        XCTAssertEqual(trace.entries[3].state?.remote, true)
    }

    func testAHeldCrossingStaysOnTheMacAndReplaysExactly() throws {
        let router = try NativeInputRouter(layout: try layout(), ids: blocks.map(\.id))
        var state = PointerRouter.State(point: .zero, remote: false, surfaceID: nil)
        var scale = InputMotionScale()
        var asked: [PointerRouter.Crossing] = []
        let push = sample(0, 400, dx: -6, at: 10)
        let before = state
        let held = PointerRouter.step(
            push, state: &state, geometry: geometry, scale: &scale, gain: 1.5,
            admit: { crossing in
                asked.append(crossing)
                return false
            }
        ) { router.step(x: $0, y: $1, dx: $2, dy: $3) }
        XCTAssertTrue(held.held)
        XCTAssertEqual(held.decision, .mac(surface: "main", warp: nil, returning: false, consume: false))
        XCTAssertFalse(state.remote)
        XCTAssertEqual(
            asked, [.toPeer(location: CGPoint(x: 0, y: 400), display: try XCTUnwrap(surfaces["main"]))],
            "the guard sees the Mac display the pointer is leaving")
        // Interior motion never asks the guard.
        _ = PointerRouter.step(
            sample(900, 500, dx: 3), state: &state, geometry: geometry, scale: &scale, gain: 1.5,
            admit: { _ in
                XCTFail("only a crossing asks")
                return true
            }
        ) { router.step(x: $0, y: $1, dx: $2, dy: $3) }
        // A recorded held sample replays as held.
        let trace = PointerTrace(
            appVersion: "test",
            entries: [
                PointerTraceEntry(
                    event: .start, state: before, layout: try layout(), localID: "main",
                    blocks: blocks, surfaces: surfaces, monitors: [monitor], gain: 1.5),
                PointerTraceEntry(event: .motion, sample: push, state: before, decision: held.decision, held: true),
            ])
        XCTAssertEqual(try PointerTraceAnalysis.replay(trace).mismatches, [])
    }

    func testALockedPointerStaysOnWindows() throws {
        let router = try NativeInputRouter(layout: try layout(), ids: blocks.map(\.id))
        var state = PointerRouter.State(point: .zero, remote: false, surfaceID: nil)
        var scale = InputMotionScale()
        let enter = PointerRouter.step(
            sample(0, 400, dx: -6), state: &state, geometry: geometry, scale: &scale, gain: 1.5
        ) { router.step(x: $0, y: $1, dx: $2, dy: $3) }
        guard case .windows("win", _, _, true) = enter.decision else { return XCTFail("enters Windows") }
        let parked = state.point
        let back = PointerRouter.step(
            sample(0, 400, dx: 400), state: &state, geometry: geometry, scale: &scale, gain: 1.5,
            admit: { $0 == .toMac ? false : true }
        ) { router.step(x: $0, y: $1, dx: $2, dy: $3) }
        XCTAssertTrue(back.held)
        guard case .windows("win", _, _, false) = back.decision else {
            return XCTFail("a held return keeps the pointer on Windows and the event from the Mac")
        }
        XCTAssertTrue(state.remote)
        XCTAssertEqual(state.point, parked)
    }

    func testUnknownNativeLocationIsReportedNotRouted() throws {
        let trace = try record([sample(3000, 500, dx: 1)])
        XCTAssertEqual(decisions(trace), [.missingSource])
    }

    func testMissingPrimarySurfaceStopsRouting() throws {
        var state = PointerRouter.State(point: .zero, remote: false, surfaceID: nil)
        var scale = InputMotionScale()
        let lost = PointerRouter.Geometry(local: blocks[0], blocks: blocks, surfaces: [:], monitors: [:])
        let outcome = PointerRouter.step(sample(1, 1), state: &state, geometry: lost, scale: &scale, gain: 1) {
            _, _, _, _ in nil
        }
        XCTAssertEqual(outcome.decision, .sourceLost)
    }

    func testRecorderIsBoundedAndKeepsTheEarliestEntries() {
        let recorder = PointerTraceRecorder(capacity: 3)
        for index in 0..<10 {
            recorder.append(PointerTraceEntry(event: .reset, note: "\(index)"))
        }
        XCTAssertTrue(recorder.isFull)
        XCTAssertEqual(recorder.entries.map(\.note), ["0", "1", "2"])
        XCTAssertEqual(PointerTraceRecorder.capacity, 10_000)
        XCTAssertEqual(PointerTraceRecorder.duration, 60)
    }

    func testWrittenTraceIsPrivateRoundTripsAndReplaysIdentically() throws {
        let trace = try record([
            sample(900, 500, dx: 3, at: 10),
            sample(700, 0, dy: -5, at: 20),
            sample(0, 400, dx: -6, at: 30),
            sample(0, 400, dx: 400, at: 40),
        ])
        let recorder = PointerTraceRecorder()
        trace.entries.forEach(recorder.append)
        let directory = FileManager.default.temporaryDirectory
            .appendingPathComponent("ShareScreen-trace-\(UUID().uuidString)")
        defer { try? FileManager.default.removeItem(at: directory) }
        let file = try recorder.write(directory: directory.path, appVersion: "test")
        let permissions = try FileManager.default.attributesOfItem(atPath: file.path)[.posixPermissions] as? NSNumber
        XCTAssertEqual(permissions?.intValue, 0o600)
        let text = try String(contentsOf: file, encoding: .utf8)
        for forbidden in ["keycode", "virtualKey", "\"vk\""] {
            XCTAssertFalse(text.contains(forbidden))
        }
        let loaded = try JSONDecoder().decode(PointerTrace.self, from: Data(text.utf8))
        XCTAssertEqual(loaded, trace)
        let replay = try PointerTraceAnalysis.replay(loaded)
        XCTAssertEqual(replay.mismatches, [])
        XCTAssertEqual(replay.replayed, loaded)
    }

    func testReplayReportsADecisionThatNoLongerMatches() throws {
        var trace = try record([sample(900, 500, dx: 3, at: 10), sample(700, 0, dy: -5, at: 20)])
        trace.entries[2].decision = .pass
        let replay = try PointerTraceAnalysis.replay(trace)
        XCTAssertEqual(replay.mismatches.map(\.index), [2])
        XCTAssertEqual(replay.mismatches.first?.recorded, .pass)
    }

    func testReplayRejectsMotionWithoutGeometryAndUnknownFormats() {
        let orphan = PointerTrace(
            appVersion: "test",
            entries: [
                PointerTraceEntry(event: .motion, sample: sample(1, 1), decision: .pass)
            ])
        XCTAssertThrowsError(try PointerTraceAnalysis.replay(orphan)) {
            XCTAssertEqual($0 as? PointerTraceAnalysis.ReplayError, .motionBeforeStart(0))
        }
        var future = orphan
        future.format = 99
        XCTAssertThrowsError(try PointerTraceAnalysis.replay(future)) {
            XCTAssertEqual($0 as? PointerTraceAnalysis.ReplayError, .unsupportedFormat(99))
        }
    }

    func testStaleEntriesMustStillBeOlderThanTheRecordedWarp() throws {
        var trace = try record([sample(700, 0, dy: -5, at: 100)])
        trace.entries.append(PointerTraceEntry(event: .stale, sample: sample(700, 0, dy: -5, at: 90)))
        XCTAssertEqual(try PointerTraceAnalysis.replay(trace).mismatches, [])
        trace.entries.append(PointerTraceEntry(event: .stale, sample: sample(700, 0, dy: -5, at: 150)))
        XCTAssertEqual(try PointerTraceAnalysis.replay(trace).mismatches.map(\.index), [3])
    }

    private func crossing(_ surface: String, at milliseconds: UInt64) -> PointerTraceEntry {
        PointerTraceEntry(
            event: .motion, sample: sample(0, 0, at: milliseconds * 1_000_000),
            decision: .mac(surface: surface, warp: nil, returning: false, consume: false))
    }

    func testBounceIsACrossingUndoneWithinTheWindow() {
        let jumpBack = PointerTrace(
            appVersion: "test",
            entries: [
                crossing("main", at: 0), crossing("extension", at: 100), crossing("main", at: 180),
            ])
        XCTAssertEqual(
            PointerTraceAnalysis.bounces(jumpBack),
            [
                .init(index: 1, from: "main", to: "extension", nanoseconds: 80_000_000)
            ])
        let deliberate = PointerTrace(
            appVersion: "test",
            entries: [
                crossing("main", at: 0), crossing("extension", at: 100), crossing("main", at: 400),
            ])
        XCTAssertEqual(PointerTraceAnalysis.bounces(deliberate), [])
        let onward = PointerTrace(
            appVersion: "test",
            entries: [
                crossing("main", at: 0), crossing("extension", at: 100),
                PointerTraceEntry(
                    event: .motion, sample: sample(0, 0, at: 150_000_000),
                    decision: .windows(monitor: "win", x: 0, y: 0, entering: true)),
            ])
        XCTAssertEqual(PointerTraceAnalysis.bounces(onward), [])
    }

    func testResetBetweenCrossingsIsNotABounce() {
        let trace = PointerTrace(
            appVersion: "test",
            entries: [
                crossing("main", at: 0), crossing("extension", at: 100),
                PointerTraceEntry(
                    event: .reset, state: .init(point: .zero, remote: false, surfaceID: nil), note: "stop"),
                crossing("main", at: 150),
            ])
        XCTAssertEqual(PointerTraceAnalysis.bounces(trace), [])
    }

    func testFreezeIsAWarpFollowedByMovementThatDoesNotMoveTheCursor() {
        func motion(_ x: Double, dx: Int64, at milliseconds: UInt64, warp: CGPoint? = nil) -> PointerTraceEntry {
            var entry = PointerTraceEntry(
                event: .motion, sample: sample(x, 10, dx: dx, at: milliseconds * 1_000_000),
                decision: .mac(surface: "main", warp: warp, returning: warp != nil, consume: warp != nil))
            if warp != nil { entry.positionedAt = milliseconds * 1_000_000 }
            return entry
        }
        let target = CGPoint(x: 100, y: 10)
        let frozen = PointerTrace(
            appVersion: "test",
            entries: [
                motion(0, dx: 5, at: 0, warp: target), motion(100, dx: 100, at: 8), motion(100, dx: 6, at: 16),
                motion(100, dx: 7, at: 200), motion(107, dx: 7, at: 260),
            ])
        XCTAssertEqual(PointerTraceAnalysis.freezes(frozen), [.init(index: 0, nanoseconds: 260_000_000, samples: 2)])
        let responsive = PointerTrace(
            appVersion: "test",
            entries: [motion(0, dx: 5, at: 0, warp: target), motion(100, dx: 100, at: 8), motion(106, dx: 6, at: 16)])
        XCTAssertEqual(PointerTraceAnalysis.freezes(responsive), [])
        let resting = PointerTrace(
            appVersion: "test",
            entries: [motion(0, dx: 5, at: 0, warp: target), motion(100, dx: 100, at: 8), motion(104, dx: 4, at: 900)])
        XCTAssertEqual(PointerTraceAnalysis.freezes(resting), [])
    }

    /// Hardware recording from 0.7.4 (names and hardware identifiers removed).
    /// It is evidence, not a regression: it shows the cursor frozen for the macOS
    /// warp suppression interval after every Windows -> Mac handoff, and that the
    /// live controller made exactly the decisions the pure router makes.
    func testHardwareTraceFrom074ShowsTheWarpFreezeAndMatchesThePureRouter() throws {
        let file = URL(fileURLWithPath: #filePath).deletingLastPathComponent()
            .appendingPathComponent("Fixtures/evidence/2026-11-26-warp-freeze-0.7.4.json")
        let trace = try JSONDecoder().decode(PointerTrace.self, from: Data(contentsOf: file))
        XCTAssertEqual(try PointerTraceAnalysis.replay(trace).mismatches, [])
        let freezes = PointerTraceAnalysis.freezes(trace)
        XCTAssertEqual(freezes.count, 6)
        XCTAssertTrue(freezes.allSatisfy { $0.nanoseconds >= 250_000_000 })
    }

    /// Hardware recording from 0.7.6 in Mac extension mode (names and hardware
    /// identifiers removed): two Windows round trips, one Mac <-> extension round
    /// trip. It shows the warp freeze fixed, and a second defect: on both
    /// Windows -> Mac returns the cursor ran ahead and was then pulled back.
    func testHardwareTraceFrom076HasNoFreezeButShowsTheReturnSnapBack() throws {
        let file = URL(fileURLWithPath: #filePath).deletingLastPathComponent()
            .appendingPathComponent("Fixtures/evidence/2026-11-26-mac-extension-0.7.6.json")
        let trace = try JSONDecoder().decode(PointerTrace.self, from: Data(contentsOf: file))
        XCTAssertEqual(try PointerTraceAnalysis.replay(trace).mismatches, [])
        XCTAssertEqual(PointerTraceAnalysis.freezes(trace), [])
        let snapBacks = PointerTraceAnalysis.snapBacks(trace)
        XCTAssertEqual(snapBacks.map(\.index), [274, 336])
        XCTAssertEqual(snapBacks.map { Int($0.points.rounded()) }, [228, 453])
    }

    func testSnapBackNeedsDiscardedSamplesThatLeftTheFrozenPosition() {
        func entry(_ event: PointerTraceEntry.Event, x: Double, returning: Bool = false) -> PointerTraceEntry {
            PointerTraceEntry(
                event: event, sample: sample(x, 10),
                decision: event == .motion
                    ? .mac(
                        surface: "main", warp: returning ? CGPoint(x: 30, y: 10) : nil, returning: returning,
                        consume: returning)
                    : nil)
        }
        let pulledBack = PointerTrace(
            appVersion: "test",
            entries: [
                entry(.motion, x: 0, returning: true), entry(.stale, x: 90), entry(.stale, x: 200),
                entry(.motion, x: 40),
            ])
        XCTAssertEqual(PointerTraceAnalysis.snapBacks(pulledBack), [.init(index: 0, points: 200)])
        let clean = PointerTrace(
            appVersion: "test",
            entries: [entry(.motion, x: 0, returning: true), entry(.stale, x: 8), entry(.motion, x: 40)])
        XCTAssertEqual(PointerTraceAnalysis.snapBacks(clean), [])
        let noStale = PointerTrace(
            appVersion: "test", entries: [entry(.motion, x: 0, returning: true), entry(.motion, x: 300)])
        XCTAssertEqual(PointerTraceAnalysis.snapBacks(noStale), [])
    }

    /// Hardware recording from 0.7.7 in Windows mode: twelve Windows -> Mac
    /// returns. After positioning first and re-associating second, the cursor
    /// neither freezes nor runs ahead, and every quick re-crossing follows a
    /// reversed hand movement.
    func testHardwareTraceFrom077ReturnsToTheMacCleanly() throws {
        let file = URL(fileURLWithPath: #filePath).deletingLastPathComponent()
            .appendingPathComponent("Fixtures/pointer-traces/2026-11-26-windows-mode-0.7.7.json")
        let trace = try JSONDecoder().decode(PointerTrace.self, from: Data(contentsOf: file))
        let returns = trace.entries.filter {
            if case .mac(_, .some, true, _)? = $0.decision { return true }
            return false
        }
        XCTAssertEqual(returns.count, 12)
        XCTAssertEqual(try PointerTraceAnalysis.replay(trace).mismatches, [])
        XCTAssertEqual(PointerTraceAnalysis.freezes(trace), [])
        XCTAssertEqual(PointerTraceAnalysis.snapBacks(trace), [])
        XCTAssertEqual(PointerTraceAnalysis.bounces(trace), [])
    }

    func testReversingTheHandIsNotABounce() {
        func move(_ surface: String, dx: Int64, at milliseconds: UInt64) -> PointerTraceEntry {
            PointerTraceEntry(
                event: .motion, sample: sample(0, 0, dx: dx, at: milliseconds * 1_000_000),
                decision: .mac(surface: surface, warp: nil, returning: false, consume: false))
        }
        let reversed = PointerTrace(
            appVersion: "test",
            entries: [move("main", dx: 5, at: 0), move("extension", dx: 40, at: 100), move("main", dx: -30, at: 180)])
        XCTAssertEqual(PointerTraceAnalysis.bounces(reversed), [])
        let sameDirection = PointerTrace(
            appVersion: "test",
            entries: [move("main", dx: 5, at: 0), move("extension", dx: 40, at: 100), move("main", dx: 12, at: 180)])
        XCTAssertEqual(PointerTraceAnalysis.bounces(sameDirection).count, 1)
    }

    /// Hardware recording from 0.7.7 in Mac extension mode. macOS had placed the
    /// virtual display at the Mac's right edge while the arrangement has it
    /// above. Logical crossings work, but pushing against the native edge lets
    /// the cursor slip across four times despite the router warping it back.
    func testHardwareTraceFrom077ShowsTheCursorLeakingAcrossTheNativeEdge() throws {
        let file = URL(fileURLWithPath: #filePath).deletingLastPathComponent()
            .appendingPathComponent("Fixtures/evidence/2026-11-26-native-edge-leak-0.7.7.json")
        let trace = try JSONDecoder().decode(PointerTrace.self, from: Data(contentsOf: file))
        XCTAssertEqual(try PointerTraceAnalysis.replay(trace).mismatches, [])
        XCTAssertEqual(PointerTraceAnalysis.freezes(trace), [])
        XCTAssertEqual(PointerTraceAnalysis.snapBacks(trace), [])
        XCTAssertEqual(PointerTraceAnalysis.nativeLeaks(trace), [833, 1241, 1637, 1707])
        let start = try XCTUnwrap(trace.entries.first)
        let native = try XCTUnwrap(start.surfaces?["\\\\.\\DISPLAY2"])
        let mac = try XCTUnwrap(start.blocks?.first { $0.id == start.localID })
        let receiver = try XCTUnwrap(start.blocks?.first { $0.id == "\\\\.\\DISPLAY2" })
        XCTAssertEqual(native.origin, CGPoint(x: 1800, y: 0), "macOS put it to the right of the Mac")
        XCTAssertEqual(receiver.y + receiver.height, mac.y, "the arrangement has it above the Mac")
        // The placement 0.7.8 requests for this arrangement shares the top edge instead.
        XCTAssertEqual(
            VirtualDisplayPlacement.alignedOrigin(
                receiver: receiver,
                macs: [.init(block: mac, native: try XCTUnwrap(start.surfaces?[mac.id]))],
                size: native.size),
            CGPoint(x: -956, y: -1080))
    }

    func testWindowsModeTraceHasNoNativeLeak() throws {
        let file = URL(fileURLWithPath: #filePath).deletingLastPathComponent()
            .appendingPathComponent("Fixtures/pointer-traces/2026-11-26-windows-mode-0.7.7.json")
        let trace = try JSONDecoder().decode(PointerTrace.self, from: Data(contentsOf: file))
        XCTAssertEqual(PointerTraceAnalysis.nativeLeaks(trace), [])
    }

    func testNativeCrossingAtASharedEdgeIsAcceptedWithoutWarping() throws {
        // The extension sits natively where the arrangement has it: above the Mac, shifted left.
        let aligned: [String: CGRect] = [
            "main": CGRect(x: 0, y: 0, width: 1800, height: 1125),
            "extension": CGRect(x: -956, y: -1080, width: 1920, height: 1080),
        ]
        let geometry = PointerRouter.Geometry(
            local: blocks[0], blocks: blocks, surfaces: aligned, monitors: ["win": monitor])
        let router = try NativeInputRouter(layout: try layout(), ids: blocks.map(\.id))
        var state = PointerRouter.State(point: CGPoint(x: 5066, y: 40), remote: false, surfaceID: "main")
        var scale = InputMotionScale()
        // macOS already moved the cursor 27 points into the extension.
        let up = PointerRouter.step(
            sample(603, -27, dx: 9, dy: -67), state: &state, geometry: geometry, scale: &scale, gain: 1.5
        ) { router.step(x: $0, y: $1, dx: $2, dy: $3) }
        XCTAssertEqual(up.decision, .mac(surface: "extension", warp: nil, returning: false, consume: false))
        XCTAssertEqual(state.surfaceID, "extension")
        XCTAssertEqual(state.point, CGPoint(x: 5066, y: -27))
        let down = PointerRouter.step(
            sample(564, 19, dx: -2, dy: 23), state: &state, geometry: geometry, scale: &scale, gain: 1.5
        ) { router.step(x: $0, y: $1, dx: $2, dy: $3) }
        XCTAssertEqual(down.decision, .mac(surface: "main", warp: nil, returning: false, consume: false))
        XCTAssertEqual(state.point, CGPoint(x: 5027, y: 19))
    }

    /// Hardware recording from 0.7.8: macOS accepted the aligned position and the
    /// cursor no longer leaks across the Mac's right edge. The recording also
    /// shows 0.7.8 still warping on crossings macOS had already performed. The
    /// current router accepts those crossings instead.
    func testHardwareTraceFrom078IsAlignedAndTheCurrentRouterStopsWarpingNativeCrossings() throws {
        let file = URL(fileURLWithPath: #filePath).deletingLastPathComponent()
            .appendingPathComponent("Fixtures/evidence/2026-11-26-aligned-placement-0.7.8.json")
        let trace = try JSONDecoder().decode(PointerTrace.self, from: Data(contentsOf: file))
        let start = try XCTUnwrap(trace.entries.first)
        XCTAssertEqual(start.surfaces?["\\\\.\\DISPLAY2"]?.origin, CGPoint(x: -956, y: -1080))
        XCTAssertEqual(PointerTraceAnalysis.nativeLeaks(trace), [])
        XCTAssertEqual(PointerTraceAnalysis.freezes(trace), [])
        func macToMacWarps(_ trace: PointerTrace) -> Int {
            trace.entries.filter {
                if case .mac(_, .some, false, _)? = $0.decision { return true }
                return false
            }.count
        }
        XCTAssertEqual(macToMacWarps(trace), 15)
        let replay = try PointerTraceAnalysis.replay(trace)
        XCTAssertEqual(macToMacWarps(replay.replayed), 0)
        XCTAssertEqual(PointerTraceAnalysis.nativeLeaks(replay.replayed), [])
    }

    /// Hardware recording from 0.7.9 in Mac extension mode with the virtual
    /// display placed according to the arrangement: 17 Mac <-> extension round
    /// trips (4 of them window drags), 10 Windows <-> Mac and 6 Windows <->
    /// extension. macOS carries the cursor across the shared edge; the router
    /// warps only when leaving Windows.
    func testHardwareTraceFrom079CrossesTheSharedEdgeWithoutAnyWarp() throws {
        let file = URL(fileURLWithPath: #filePath).deletingLastPathComponent()
            .appendingPathComponent("Fixtures/pointer-traces/2026-11-26-mac-extension-0.7.9.json")
        let trace = try JSONDecoder().decode(PointerTrace.self, from: Data(contentsOf: file))
        XCTAssertEqual(try PointerTraceAnalysis.replay(trace).mismatches, [])
        XCTAssertEqual(PointerTraceAnalysis.freezes(trace), [])
        XCTAssertEqual(PointerTraceAnalysis.snapBacks(trace), [])
        XCTAssertEqual(PointerTraceAnalysis.nativeLeaks(trace), [])
        XCTAssertEqual(PointerTraceAnalysis.bounces(trace), [])
        XCTAssertEqual(trace.entries.filter { $0.event == .stale }.count, 0)
        var macToMacWarps = 0
        var returnsFromWindows = 0
        var surfaceChanges = 0
        var surface: String?
        for entry in trace.entries {
            guard case .mac(let id, let warp, let returning, _)? = entry.decision else {
                if case .windows? = entry.decision { surface = nil }
                continue
            }
            if warp != nil { if returning { returnsFromWindows += 1 } else { macToMacWarps += 1 } }
            if let previous = surface, previous != id { surfaceChanges += 1 }
            surface = id
        }
        XCTAssertEqual(macToMacWarps, 0)
        XCTAssertEqual(returnsFromWindows, 16)
        XCTAssertEqual(surfaceChanges, 34)
    }

    /// Hardware traces dropped into Fixtures/pointer-traces become regressions:
    /// replayed through today's router they must not jump back across an edge.
    func testRecordedTracesReplayWithoutBounces() throws {
        let folder = URL(fileURLWithPath: #filePath).deletingLastPathComponent()
            .appendingPathComponent("Fixtures/pointer-traces")
        let files = ((try? FileManager.default.contentsOfDirectory(at: folder, includingPropertiesForKeys: nil)) ?? [])
            .filter { $0.pathExtension == "json" }
        for file in files {
            let trace = try JSONDecoder().decode(PointerTrace.self, from: Data(contentsOf: file))
            let replay = try PointerTraceAnalysis.replay(trace)
            XCTAssertEqual(PointerTraceAnalysis.bounces(replay.replayed), [], file.lastPathComponent)
        }
    }
}
