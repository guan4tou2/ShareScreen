#pragma once
// Which colour set the manager window uses (0.15): Windows' app theme picks light or dark,
// and high contrast always wins over both.
#include "workspace_ui.hpp"
namespace sharescreen::theme {
struct Choice {
    const WorkspaceUI::Palette* palette;
    bool dark;          // dark title bar and dark common controls
    bool systemColors;  // high contrast: use the system colours instead of the palette
};
inline Choice choose(bool appsUseLight, bool highContrast) {
    return {appsUseLight ? &WorkspaceUI::lightPalette : &WorkspaceUI::darkPalette,
            !highContrast && !appsUseLight, highContrast};
}
inline unsigned long rgb24(unsigned rgb) {  // 0xRRGGBB to a Windows COLORREF (0x00BBGGRR)
    return (unsigned long)((rgb >> 16) & 255) | ((unsigned long)((rgb >> 8) & 255) << 8) |
           ((unsigned long)(rgb & 255) << 16);
}
}  // namespace sharescreen::theme
