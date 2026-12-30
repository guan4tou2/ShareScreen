import AppKit
import XCTest

@testable import ShareScreenApp

final class FilePasteTests: XCTestCase {
    private final class FileBoard: PasteboardAccess {
        var changeCount = 1
        var typeIdentifiers: [String] = []
        var files: [URL] = []
        var text: String?
        func plainText() -> String? { text }
        func write(_ text: String) -> Int {
            self.text = text
            files = []
            changeCount += 1
            return changeCount
        }
        func fileURLs() -> [URL] { files }
        func writeFiles(_ urls: [URL]) -> Int {
            files = urls
            text = nil
            changeCount += 2
            return changeCount
        }
        func copyFiles(_ urls: [URL]) {
            files = urls
            text = urls.first?.lastPathComponent
            typeIdentifiers = ["public.file-url", "public.utf8-plain-text"]
            changeCount += 1
        }
        func copyText(_ value: String) {
            files = []
            text = value
            typeIdentifiers = ["public.utf8-plain-text"]
            changeCount += 1
        }
    }

    func testCopiedFilesAreAnnouncedInsteadOfTheirNamesAndWithdrawnByTheNextCopy() {
        let board = FileBoard()
        var sync = ClipboardSync(pasteboard: board)
        let file = URL(fileURLWithPath: "/tmp/報告.pdf")
        board.copyFiles([file])
        XCTAssertEqual(sync.localFiles(), [file])
        XCTAssertTrue(sync.holdsFiles)
        XCTAssertNil(sync.localChange(), "the file name is not sent as text")
        board.copyText("hello")
        XCTAssertEqual(sync.localFiles(), [], "text replaced the files")
        XCTAssertEqual(sync.localChange(), "hello")
        board.copyText("again")
        XCTAssertNil(sync.localFiles(), "no files before, nothing to withdraw")
    }

    func testFilesFromWindowsAreNotAnnouncedBack() {
        let board = FileBoard()
        var sync = ClipboardSync(pasteboard: board)
        sync.applyFiles([URL(fileURLWithPath: "/tmp/a.txt")])
        XCTAssertNil(sync.localFiles())
        XCTAssertFalse(sync.holdsFiles)
    }

    func testOnlyAPlainPasteKeyCounts() {
        XCTAssertTrue(FilePasteGate.isMacPaste(code: 9, flags: .maskCommand))
        XCTAssertFalse(FilePasteGate.isMacPaste(code: 9, flags: [.maskCommand, .maskShift]), "paste and match style")
        XCTAssertFalse(FilePasteGate.isMacPaste(code: 9, flags: []))
        XCTAssertFalse(FilePasteGate.isMacPaste(code: 8, flags: .maskCommand))
        XCTAssertTrue(FilePasteGate.isWindowsPaste(code: 9, heldOnWindows: [59]))
        XCTAssertTrue(FilePasteGate.isWindowsPaste(code: 9, heldOnWindows: [62]))
        XCTAssertFalse(FilePasteGate.isWindowsPaste(code: 9, heldOnWindows: [59, 56]), "Ctrl+Shift+V")
        XCTAssertFalse(FilePasteGate.isWindowsPaste(code: 9, heldOnWindows: [55]), "Win+V is clipboard history")
        XCTAssertFalse(FilePasteGate.isWindowsPaste(code: 9, heldOnWindows: []))
    }

    func testAPasteOnTheComputerThatCopiedLastIsLeftAlone() {
        var state = PasteState()
        state.available = true
        state.remote = [.init(name: "a.txt", size: 5)]
        XCTAssertTrue(FilePasteGate.fetchesFromWindows(state, notedChange: 7, changeCount: 7))
        XCTAssertFalse(
            FilePasteGate.fetchesFromWindows(state, notedChange: 7, changeCount: 8),
            "something was copied on the Mac after Windows copied the files")
        XCTAssertFalse(FilePasteGate.fetchesFromWindows(state, notedChange: nil, changeCount: 7))
        state.status.phase = "receiving"
        XCTAssertFalse(FilePasteGate.fetchesFromWindows(state, notedChange: 7, changeCount: 7), "one paste at a time")
        state.status.phase = "idle"
        state.available = false
        XCTAssertFalse(FilePasteGate.fetchesFromWindows(state, notedChange: 7, changeCount: 7), "older peer")

        var mac = PasteState()
        mac.available = true
        mac.local = true
        XCTAssertTrue(FilePasteGate.pushesToWindows(mac, holdsFiles: true))
        XCTAssertFalse(FilePasteGate.pushesToWindows(mac, holdsFiles: false))
        mac.local = false
        XCTAssertFalse(
            FilePasteGate.pushesToWindows(mac, holdsFiles: true), "Windows copied after the Mac: its own paste")
    }

    func testPasteStateDecodesTheSessionJSON() throws {
        let json = """
            {"available":true,"local":false,"remote":[{"name":"a.txt","size":5}],"remote_transfer":3,
             "status":{"phase":"ready","transfer":3,"names":["a.txt"],"done":1,"paths":["/tmp/a.txt"],"error":null},
             "progress":{"sent":0,"send_total":0,"received":1,"receive_total":1}}
            """
        let state = try JSONDecoder().decode(PasteState.self, from: Data(json.utf8))
        XCTAssertEqual(state.remote_transfer, 3)
        XCTAssertEqual(state.status.paths, ["/tmp/a.txt"])
        XCTAssertEqual(state.progress.receive_total, 1)
    }
}
