import AppKit
import SwiftUI
import XCTest

@testable import ShareScreenApp

/// Task 4.4: the live quality capsule and the 300 pt menu bar popover.
final class MenuPopoverTests: XCTestCase {
    func testLiveQualityReadsAsOneShortLine() {
        var profile = StreamProfile()
        profile.height = 1080
        profile.fps = 60
        profile.hevc = true
        XCTAssertEqual(AppState.liveQuality(wireless: false, rtt: 2.4, profile: profile), "有線，2 ms，1080p60 HEVC")
        profile.hevc = false
        XCTAssertEqual(AppState.liveQuality(wireless: true, rtt: 0.3, profile: profile), "Wi-Fi，<1 ms，1080p60 H.264")
        XCTAssertEqual(AppState.liveQuality(wireless: true, rtt: nil, profile: profile), "Wi-Fi，1080p60 H.264")
        XCTAssertFalse(AppState.liveQuality(wireless: false, rtt: 1, profile: profile).contains("·"))
    }
    func testSpeedPresetsAreRecognised() {
        for preset in SpeedPreset.allCases {
            XCTAssertEqual(SpeedPreset.matching(pointer: preset.pointer, scroll: preset.scroll), preset)
        }
        XCTAssertNil(SpeedPreset.matching(pointer: 9, scroll: 9))
    }
    func testPopoverKeepsItsWidth() {
        _ = NSApplication.shared
        let dir = FileManager.default.temporaryDirectory.appendingPathComponent(UUID().uuidString)
        defer { try? FileManager.default.removeItem(at: dir) }
        let app = AppState(store: ConfigStore(directory: dir.path), demoProvider: { "{}" })
        let view = NSHostingView(rootView: MenuBarView(app: app).modifier(WorkspaceTheme()))
        XCTAssertEqual(view.fittingSize.width, 300, accuracy: 1)
        if let destination = ProcessInfo.processInfo.environment["SHARESCREEN_QA_PREVIEWS"] {
            view.frame.size = view.fittingSize
            view.layoutSubtreeIfNeeded()
            if let bitmap = view.bitmapImageRepForCachingDisplay(in: view.bounds) {
                view.cacheDisplay(in: view.bounds, to: bitmap)
                try? bitmap.representation(using: .png, properties: [:])?.write(
                    to: URL(fileURLWithPath: destination).appendingPathComponent("menubar.png"))
            }
        }
    }
}
