import AppKit
import SwiftUI
import XCTest

@testable import ShareScreenApp

/// Task 4.3: the arrangement lives in the Displays tab with an inspector.
final class ArrangementCanvasTests: XCTestCase {
    private func app() -> (AppState, URL) {
        let dir = FileManager.default.temporaryDirectory.appendingPathComponent(UUID().uuidString)
        return (AppState(store: ConfigStore(directory: dir.path), demoProvider: { "{}" }), dir)
    }
    func testEditorFitsWideAndNarrowWindows() {
        _ = NSApplication.shared
        let (app, dir) = app()
        defer { try? FileManager.default.removeItem(at: dir) }
        for width: CGFloat in [560, 900] {
            let view = NSHostingView(
                rootView: ArrangementEditor(app: app).frame(width: width).modifier(WorkspaceTheme()))
            XCTAssertEqual(view.fittingSize.width, width, accuracy: 1)
            XCTAssertGreaterThanOrEqual(view.fittingSize.height, 460)
            if let destination = ProcessInfo.processInfo.environment["SHARESCREEN_QA_PREVIEWS"] {
                view.frame.size = CGSize(width: width, height: view.fittingSize.height)
                view.layoutSubtreeIfNeeded()
                if let bitmap = view.bitmapImageRepForCachingDisplay(in: view.bounds) {
                    view.cacheDisplay(in: view.bounds, to: bitmap)
                    try? bitmap.representation(using: .png, properties: [:])?.write(
                        to: URL(fileURLWithPath: destination).appendingPathComponent("arrange-\(Int(width)).png"))
                }
            }
        }
    }
    func testComputersHaveTheirOwnMarks() {
        XCTAssertEqual(ScreenStyle.systemIcon(local: true, peer: "windows"), "applelogo")
        XCTAssertEqual(ScreenStyle.systemIcon(local: false, peer: "windows"), "pc")
        XCTAssertEqual(ScreenStyle.systemIcon(local: false, peer: "macos"), "applelogo")
        XCTAssertEqual(ScreenStyle.systemIcon(local: false, peer: nil), "pc")
        for name in ["applelogo", "pc"] {
            XCTAssertNotNil(NSImage(systemSymbolName: name, accessibilityDescription: nil), name)
        }
        XCTAssertNotEqual(ScreenStyle.fill(local: true), ScreenStyle.fill(local: false))
    }
}
