import AppKit
import XCTest

@testable import ShareScreenApp

final class ClipboardSyncTests: XCTestCase {
    private final class FakePasteboard: PasteboardAccess {
        var changeCount = 10
        var typeIdentifiers = ["public.utf8-plain-text"]
        var text: String? = "already here"
        var writes: [String] = []
        func plainText() -> String? { text }
        func write(_ text: String) -> Int {
            writes.append(text)
            self.text = text
            typeIdentifiers = ["public.utf8-plain-text"]
            changeCount += 2  // clearContents and setString each advance it
            return changeCount
        }
        func copy(_ text: String?, types: [String] = ["public.utf8-plain-text"]) {
            self.text = text
            typeIdentifiers = types
            changeCount += 1
        }
    }

    func testOnlyTextCopiedAfterStartingIsShared() {
        let pasteboard = FakePasteboard()
        var sync = ClipboardSync(pasteboard: pasteboard)
        XCTAssertNil(sync.localChange(), "what was on the clipboard before is not shared")
        pasteboard.copy("新複製的文字")
        XCTAssertEqual(sync.localChange(), "新複製的文字")
        XCTAssertNil(sync.localChange(), "the same copy is reported once")
        pasteboard.copy("again")
        sync.reset()
        XCTAssertNil(sync.localChange(), "reset starts from the current content")
    }

    func testTextFromWindowsIsWrittenAndNotSentBack() {
        let pasteboard = FakePasteboard()
        var sync = ClipboardSync(pasteboard: pasteboard)
        sync.apply("copied on Windows")
        XCTAssertEqual(pasteboard.writes, ["copied on Windows"])
        XCTAssertNil(sync.localChange(), "our own write is not a local copy")
        pasteboard.copy("typed on the Mac")
        XCTAssertEqual(sync.localChange(), "typed on the Mac")
    }

    func testPrivateEmptyNonTextAndOversizedContentStaysLocal() {
        let pasteboard = FakePasteboard()
        var sync = ClipboardSync(pasteboard: pasteboard)
        for marker in ClipboardSync.privateTypes.sorted() {
            pasteboard.copy("hunter2", types: ["public.utf8-plain-text", marker])
            XCTAssertNil(sync.localChange(), marker)
        }
        pasteboard.copy(nil, types: ["public.png"])
        XCTAssertNil(sync.localChange(), "an image is not shared")
        pasteboard.copy("")
        XCTAssertNil(sync.localChange())
        pasteboard.copy(String(repeating: "字", count: ClipboardSync.maximumBytes / 3 + 1))
        XCTAssertNil(sync.localChange(), "too long is not sent at all")
        pasteboard.copy(String(repeating: "x", count: ClipboardSync.maximumBytes))
        XCTAssertEqual(sync.localChange()?.utf8.count, ClipboardSync.maximumBytes)
        // A private copy is skipped for good, not sent on the next poll.
        pasteboard.copy("secret", types: ["org.nspasteboard.ConcealedType"])
        XCTAssertNil(sync.localChange())
        XCTAssertNil(sync.localChange())
    }

    func testOversizedOrEmptyTextFromWindowsIsNotWritten() {
        let pasteboard = FakePasteboard()
        var sync = ClipboardSync(pasteboard: pasteboard)
        sync.apply("")
        sync.apply(String(repeating: "x", count: ClipboardSync.maximumBytes + 1))
        XCTAssertTrue(pasteboard.writes.isEmpty)
    }

    func testSettingIsStoredAndMissingMeansOn() throws {
        var config = StoredConfigV1()
        XCTAssertNil(config.clipboardSync)
        config.clipboardSync = false
        let decoded = try ConfigStore.decode(try ConfigStore.encode(config))
        XCTAssertEqual(decoded.clipboardSync, false)
        let old = try ConfigStore.decode(Data(#"{"version":1}"#.utf8))
        XCTAssertNil(old.clipboardSync, "older settings files have no key; the app treats that as on")
        let snapshot = try JSONDecoder().decode(
            SessionSnapshot.self,
            from: Data(#"{"state":"connected","error":null,"peer_fingerprint":null,"monitors":[]}"#.utf8))
        XCTAssertNil(snapshot.clipboard_supported)
    }
}

extension ClipboardSyncTests {
    private final class ImageBoard: PasteboardAccess {
        var changeCount = 0
        var typeIdentifiers = ["public.png"]
        var payload = Data(
            base64Encoded:
                "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAQAAAC1HAwCAAAAC0lEQVR42mNk+A8AAQUBAScY42YAAAAASUVORK5CYII=")!
        func png() -> Data? { payload }
        func writePNG(_ data: Data) -> Int {
            payload = data
            changeCount += 1
            return changeCount
        }
        func plainText() -> String? { nil }
        func write(_ text: String) -> Int { changeCount }
    }
    func testPNGOnlyNewPublicCopiesNoEcho() throws {
        let board = ImageBoard()
        var sync = ClipboardSync(pasteboard: board)
        XCTAssertNil(sync.localPNG())
        board.changeCount += 1
        board.typeIdentifiers.append("org.nspasteboard.ConcealedType")
        XCTAssertNil(sync.localPNG())
        board.changeCount += 1
        board.typeIdentifiers = ["public.png"]
        let wire = try XCTUnwrap(sync.localPNG())
        sync.applyPNG(wire)
        XCTAssertEqual(board.changeCount, 3)
        XCTAssertNil(sync.localPNG())
        sync.applyPNG("ShareScreen-PNG/1:AA==")
        XCTAssertEqual(board.changeCount, 3)
        XCTAssertFalse(ClipboardSync.validPNG(Data(count: 4194305)))
    }
    func testOtherImageTypesShareOnlyWithoutText() {
        XCTAssertTrue(ClipboardSync.sharesImage(["public.tiff"]))
        XCTAssertTrue(ClipboardSync.sharesImage(["public.jpeg", "public.file-url"]))
        XCTAssertFalse(ClipboardSync.sharesImage(["public.rtf", "public.tiff", "public.utf8-plain-text"]))
        XCTAssertTrue(ClipboardSync.sharesImage(["public.png", "public.utf8-plain-text"]))
        XCTAssertFalse(ClipboardSync.sharesImage(["public.utf8-plain-text"]))
    }
    func testTIFFOnTheSystemPasteboardBecomesPNG() throws {
        let image = try XCTUnwrap(
            NSBitmapImageRep(
                bitmapDataPlanes: nil, pixelsWide: 3, pixelsHigh: 2, bitsPerSample: 8, samplesPerPixel: 4,
                hasAlpha: true, isPlanar: false, colorSpaceName: .deviceRGB, bytesPerRow: 0, bitsPerPixel: 0))
        let tiff = try XCTUnwrap(image.tiffRepresentation)
        let board = NSPasteboard.general
        let saved = board.pasteboardItems?.compactMap { item -> NSPasteboardItem? in
            let copy = NSPasteboardItem()
            for type in item.types { if let data = item.data(forType: type) { copy.setData(data, forType: type) } }
            return copy
        }
        defer {
            board.clearContents()
            if let saved { board.writeObjects(saved) }
        }
        board.clearContents()
        board.setData(tiff, forType: .tiff)
        let png = try XCTUnwrap(SystemPasteboard().png())
        XCTAssertTrue(ClipboardSync.validPNG(png))
        XCTAssertEqual(NSBitmapImageRep(data: png)?.pixelsWide, 3)
    }
}
