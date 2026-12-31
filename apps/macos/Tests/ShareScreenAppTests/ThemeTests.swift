import AppKit
import SwiftUI
import XCTest

@testable import ShareScreenApp

/// Unified dark theme ("Soft Mist Teal" / 柔霧青): every surface resolves to the same palette
/// regardless of the system appearance.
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
    func testUnifiedPaletteAcrossAppearances() {
        let pairs: [(Color, Int)] = [
            (WorkspacePalette.window, WorkspaceUI.colorWindow),
            (WorkspacePalette.card, WorkspaceUI.colorCard),
            (WorkspacePalette.accent, WorkspaceUI.colorAccent),
            (WorkspacePalette.sidebar, WorkspaceUI.colorSidebar),
            (WorkspacePalette.accentTint, WorkspaceUI.colorAccentTint),
        ]
        for (color, expected) in pairs {
            XCTAssertEqual(resolved(color, .darkAqua), expected)
            XCTAssertEqual(resolved(color, .aqua), expected)
        }
    }
}
