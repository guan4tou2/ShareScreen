import XCTest

@testable import ShareScreenApp

final class CursorOverlayTests: XCTestCase {
    private let display = CGRect(x: -956, y: -1080, width: 1920, height: 1080)

    func testPositionIsRelativeToTheVirtualDisplayAndNilOutsideIt() {
        XCTAssertEqual(
            CursorOverlay.position(location: CGPoint(x: -956, y: -1080), display: display), .init(x: 0, y: 0))
        XCTAssertEqual(
            CursorOverlay.position(location: CGPoint(x: 4.5, y: -0.5), display: display), .init(x: 960, y: 1079))
        XCTAssertNil(CursorOverlay.position(location: CGPoint(x: 500, y: 10), display: display), "on the main display")
        XCTAssertNil(
            CursorOverlay.position(location: CGPoint(x: 964, y: -500), display: display), "right edge is outside")
        XCTAssertNil(CursorOverlay.position(location: CGPoint(x: Double.nan, y: 0), display: display))
        XCTAssertNil(CursorOverlay.position(location: .zero, display: .zero))
    }

    func testHiDPIDisplayMapsPointsToStreamPixels() {
        let retina = CGRect(x: 0, y: 0, width: 960, height: 540)
        XCTAssertEqual(
            CursorOverlay.position(location: CGPoint(x: 480, y: 270), display: retina), .init(x: 960, y: 540))
        XCTAssertEqual(
            CursorOverlay.position(location: CGPoint(x: 959.9, y: 539.9), display: retina), .init(x: 1919, y: 1079))
    }

    private func solid(width: Int, height: Int, red: CGFloat, alpha: CGFloat) throws -> CGImage {
        let context = try XCTUnwrap(
            CGContext(
                data: nil, width: width, height: height, bitsPerComponent: 8, bytesPerRow: width * 4,
                space: CGColorSpace(name: CGColorSpace.sRGB)!,
                bitmapInfo: CGImageAlphaInfo.premultipliedLast.rawValue))
        context.setFillColor(CGColor(srgbRed: red, green: 0, blue: 0, alpha: alpha))
        context.fill(CGRect(x: 0, y: 0, width: width, height: height))
        return try XCTUnwrap(context.makeImage())
    }

    func testRenderProducesPremultipliedBGRAAtStreamScale() throws {
        let picture = try XCTUnwrap(
            CursorOverlay.render(
                try solid(width: 10, height: 20, red: 1, alpha: 1), pointSize: CGSize(width: 10, height: 20),
                hotSpot: CGPoint(x: 3, y: 4), scale: 1))
        XCTAssertEqual([picture.width, picture.height, picture.hotX, picture.hotY], [10, 20, 3, 4])
        XCTAssertEqual(picture.bgra.count, 10 * 20 * 4)
        // BGRA: opaque red is 00 00 FF FF.
        XCTAssertEqual(Array(picture.bgra.prefix(4)), [0, 0, 255, 255])

        let half = try XCTUnwrap(
            CursorOverlay.render(
                try solid(width: 4, height: 4, red: 1, alpha: 0.5), pointSize: CGSize(width: 4, height: 4),
                hotSpot: .zero, scale: 1))
        let pixel = Array(half.bgra.prefix(4))
        XCTAssertEqual(pixel[3], 128, accuracy: 1)
        XCTAssertEqual(pixel[2], 128, accuracy: 2, "red is premultiplied by alpha")
        XCTAssertEqual(pixel[0], 0)
    }

    func testOversizedCursorIsShrunkToTheProtocolLimitWithItsHotSpot() throws {
        let image = try solid(width: 64, height: 128, red: 1, alpha: 1)
        let picture = try XCTUnwrap(
            CursorOverlay.render(
                image, pointSize: CGSize(width: 64, height: 128), hotSpot: CGPoint(x: 32, y: 64), scale: 1))
        XCTAssertEqual([picture.width, picture.height], [24, 48])
        XCTAssertEqual([picture.hotX, picture.hotY], [12, 24])
        XCTAssertLessThanOrEqual(picture.bgra.count, CursorOverlay.maxEdge * CursorOverlay.maxEdge * 4)
        // A HiDPI display doubles the picture, still within the limit.
        let doubled = try XCTUnwrap(
            CursorOverlay.render(
                try solid(width: 17, height: 23, red: 0, alpha: 1), pointSize: CGSize(width: 17, height: 23),
                hotSpot: CGPoint(x: 4, y: 4), scale: 2))
        XCTAssertEqual([doubled.width, doubled.height, doubled.hotX, doubled.hotY], [34, 46, 8, 8])
        XCTAssertNil(CursorOverlay.render(image, pointSize: .zero, hotSpot: .zero, scale: 1))
        XCTAssertNil(CursorOverlay.render(image, pointSize: CGSize(width: 4, height: 4), hotSpot: .zero, scale: 0))
    }

    private final class Recorder {
        var positions: [(CursorOverlay.Position, Bool)] = []
        var pictures: [CursorOverlay.Picture] = []
        var accept = true
    }

    private func picture(_ seed: UInt8) -> CursorOverlay.Picture {
        .init(width: 1, height: 1, hotX: 0, hotY: 0, bgra: Data([seed, seed, seed, 255]))
    }

    private func sender(
        at location: @escaping () -> CGPoint?, picture: @escaping () -> CursorOverlay.Picture?, into recorder: Recorder
    ) -> CursorOverlayTracker {
        let sender = CursorOverlayTracker(
            location: location, display: { [display] in display }, picture: { _ in picture() })
        sender.sendPosition = { position, visible in
            if recorder.accept { recorder.positions.append((position, visible)) }
            return recorder.accept
        }
        sender.sendPicture = { picture in
            if recorder.accept { recorder.pictures.append(picture) }
            return recorder.accept
        }
        return sender
    }

    func testOnlyChangesAreSentAndTheCursorIsHiddenWhenItLeaves() {
        let recorder = Recorder()
        var location: CGPoint? = CGPoint(x: 0, y: -540)
        var current = picture(1)
        let sender = sender(at: { location }, picture: { current }, into: recorder)
        sender.poll()
        XCTAssertTrue(recorder.positions.isEmpty, "nothing before start")
        sender.start()
        sender.poll()
        sender.poll()
        XCTAssertEqual(recorder.pictures, [picture(1)], "picture first, once")
        XCTAssertEqual(recorder.positions.map(\.0), [.init(x: 956, y: 540)])
        XCTAssertEqual(recorder.positions.map(\.1), [true])

        location = CGPoint(x: 10, y: -540)
        sender.poll()
        XCTAssertEqual(recorder.positions.count, 2)

        // The picture is re-checked at a lower rate than the position.
        current = picture(2)
        for _ in 0..<CursorOverlayTracker.picturePolls { sender.poll() }
        XCTAssertEqual(recorder.pictures, [picture(1), picture(2)])
        XCTAssertEqual(recorder.positions.count, 2, "an unchanged position is not repeated")

        location = CGPoint(x: 500, y: 300)  // back on the main display
        sender.poll()
        sender.poll()
        XCTAssertEqual(recorder.positions.count, 3)
        XCTAssertEqual(recorder.positions.last?.1, false)

        location = CGPoint(x: 10, y: -540)
        sender.poll()
        XCTAssertEqual(recorder.positions.last?.1, true, "shown again on return")
        XCTAssertEqual(recorder.pictures.count, 2, "same picture is not resent")
        sender.stop()
        XCTAssertEqual(recorder.positions.last?.1, false, "stopping hides the cursor")
    }

    func testRejectedUpdatesAreRetriedInsteadOfBeingLost() {
        let recorder = Recorder()
        recorder.accept = false
        let sender = sender(at: { CGPoint(x: 0, y: -540) }, picture: { self.picture(1) }, into: recorder)
        sender.start()
        sender.poll()
        sender.poll()
        XCTAssertTrue(recorder.positions.isEmpty && recorder.pictures.isEmpty)
        recorder.accept = true
        sender.poll()
        XCTAssertEqual(recorder.pictures.count, 1)
        XCTAssertEqual(recorder.positions.count, 1)
        sender.stop()
    }

    func testMouseEventsUpdateThePositionWithoutWaitingForTheTimer() {
        let recorder = Recorder()
        var pictures = 0
        let sender = sender(
            at: { nil },
            picture: {
                pictures += 1
                return self.picture(1)
            }, into: recorder)
        sender.update(location: CGPoint(x: 0, y: -540))
        XCTAssertTrue(recorder.positions.isEmpty, "nothing before start")
        sender.start()
        sender.update(location: CGPoint(x: 0, y: -540))
        XCTAssertEqual(recorder.positions.map(\.0), [.init(x: 956, y: 540)])
        XCTAssertEqual(recorder.pictures.count, 1, "the picture goes out when the cursor arrives")
        for step in 1...50 { sender.update(location: CGPoint(x: Double(step), y: -540)) }
        XCTAssertEqual(recorder.positions.count, 51, "every event is sent")
        XCTAssertEqual(pictures, 1, "events never re-render the cursor picture")
        sender.update(location: CGPoint(x: 50, y: -540))
        XCTAssertEqual(recorder.positions.count, 51, "an unchanged position is not repeated")
        sender.update(location: CGPoint(x: 300, y: 300))
        XCTAssertEqual(recorder.positions.last?.1, false, "leaving the display hides it at once")
        sender.stop()
    }

    /// Entering Windows from the extension freezes the Mac cursor on the extension.
    /// The overlay must disappear at once and stay hidden until the Mac owns the pointer again.
    func testOverlayIsHiddenWhileWindowsOwnsThePointer() {
        let recorder = Recorder()
        let frozen = CGPoint(x: -658, y: -0.5)  // bottom row of the extension, where the cursor left it
        let sender = sender(at: { frozen }, picture: { self.picture(1) }, into: recorder)
        sender.start()
        sender.poll()
        XCTAssertEqual(recorder.positions.last?.1, true)
        sender.suspended = true
        XCTAssertEqual(recorder.positions.count, 2)
        XCTAssertEqual(recorder.positions.last?.1, false, "hidden the moment Windows takes over")
        for _ in 0..<10 { sender.poll() }
        sender.update(location: frozen)
        XCTAssertEqual(recorder.positions.count, 2, "the frozen cursor is never drawn")
        sender.suspended = false
        sender.update(location: CGPoint(x: -600, y: -40))
        XCTAssertEqual(recorder.positions.last?.1, true, "shown again when the Mac owns the pointer")
        XCTAssertEqual(recorder.positions.count, 3)
        sender.stop()
    }

    func testHideIsRetriedWhenItCouldNotBeQueued() {
        let recorder = Recorder()
        let sender = sender(at: { CGPoint(x: 0, y: -540) }, picture: { self.picture(1) }, into: recorder)
        sender.start()
        sender.poll()
        recorder.accept = false
        sender.suspended = true
        XCTAssertEqual(recorder.positions.count, 1, "the hide was rejected")
        recorder.accept = true
        sender.poll()
        XCTAssertEqual(recorder.positions.last?.1, false, "and delivered on the next poll")
        sender.stop()
    }

    /// The threaded sender keeps working when nothing runs the main thread's
    /// timers: mouse events and its own queue timer are enough.
    func testThreadedSenderDeliversFromItsOwnQueue() {
        let lock = NSLock()
        var positions: [(CursorOverlay.Position, Bool)] = []
        var pictures = 0
        var location = CGPoint(x: 0, y: -540)
        let sender = CursorOverlaySender(
            location: {
                lock.lock()
                defer { lock.unlock() }
                return location
            }, display: { [display] in display }, currentPicture: { _ in self.picture(1) },
            sendPosition: { position, visible in
                lock.lock()
                positions.append((position, visible))
                lock.unlock()
                return true
            },
            sendPicture: { _ in
                lock.lock()
                pictures += 1
                lock.unlock()
                return true
            })
        sender.start()
        sender.update(location: CGPoint(x: 0, y: -540))
        sender.flush()
        lock.lock()
        XCTAssertEqual(positions.map(\.0), [.init(x: 956, y: 540)])
        XCTAssertEqual(pictures, 1)
        location = CGPoint(x: 100, y: -540)
        lock.unlock()
        // No event this time: the queue timer must pick the new position up by itself.
        let deadline = Date().addingTimeInterval(2)
        var seen = false
        while !seen && Date() < deadline {
            Thread.sleep(forTimeInterval: 0.01)
            lock.lock()
            seen = positions.contains { $0.0 == .init(x: 1056, y: 540) }
            lock.unlock()
        }
        XCTAssertTrue(seen, "the private queue polls without the main run loop")
        sender.setSuspended(true)
        sender.flush()
        lock.lock()
        XCTAssertEqual(positions.last?.1, false)
        let count = positions.count
        lock.unlock()
        Thread.sleep(forTimeInterval: 0.05)
        sender.stop()
        lock.lock()
        XCTAssertEqual(positions.count, count, "nothing is drawn while Windows owns the pointer")
        lock.unlock()
    }

    func testOlderSessionLibraryWithoutTheFieldMeansNoOverlay() throws {
        let old = try JSONDecoder().decode(
            VideoSnapshot.self, from: Data(#"{"phase":"ready","stream_id":7,"monitor":"m","error":null}"#.utf8))
        XCTAssertNil(old.cursor_overlay)
        let new = try JSONDecoder().decode(
            VideoSnapshot.self,
            from: Data(#"{"phase":"ready","stream_id":7,"monitor":"m","error":null,"cursor_overlay":true}"#.utf8))
        XCTAssertEqual(new.cursor_overlay, true)
    }
}
