import AppKit
import SwiftUI
import XCTest

@testable import ShareScreenApp

/// Task 4.1: the workspace palette follows the system appearance.
final class ThemeTests: XCTestCase {
    private func resolved(_ color: Color, _ name: NSAppearance.Name) -> Int {
        var rgb = 0
        NSAppearance(named: name)!.performAsCurrentDrawingAppearance {
            let c = NSColor(color).usingColorSpace(.sRGB)!
            rgb =
                Int((c.redComponent * 255).rounded()) << 16 | Int((c.greenComponent * 255).rounded()) << 8
                | Int((c.blueComponent * 255).rounded())
        }
        return rgb
    }
    func testEachSurfaceHasADarkAndALightValue() {
        let pairs: [(Color, Int, Int)] = [
            (WorkspacePalette.window, WorkspaceUI.colorWindow, WorkspaceUI.colorWindowLight),
            (WorkspacePalette.card, WorkspaceUI.colorCard, WorkspaceUI.colorCardLight),
            (WorkspacePalette.accent, WorkspaceUI.colorAccent, WorkspaceUI.colorAccentLight),
            (WorkspacePalette.sidebar, WorkspaceUI.colorSidebar, WorkspaceUI.colorSidebarLight),
            (WorkspacePalette.accentTint, WorkspaceUI.colorAccentTint, WorkspaceUI.colorAccentTintLight),
        ]
        for (color, dark, light) in pairs {
            XCTAssertNotEqual(dark, light)
            XCTAssertEqual(resolved(color, .darkAqua), dark)
            XCTAssertEqual(resolved(color, .aqua), light)
        }
    }
    func testHighContrastKeepsItsLightness() {
        XCTAssertTrue(WorkspacePalette.isDark(NSAppearance(named: .accessibilityHighContrastDarkAqua)!))
        XCTAssertFalse(WorkspacePalette.isDark(NSAppearance(named: .accessibilityHighContrastAqua)!))
        XCTAssertFalse(WorkspacePalette.isDark(NSAppearance(named: .aqua)!))
    }
}
