#pragma once
// Unified dark theme for the manager window; Windows high contrast always wins.
#include <cwchar>
#include <string>
#include "workspace_ui.hpp"
namespace sharescreen::theme {
struct Choice {
    const WorkspaceUI::Palette* palette;
    bool dark;          // dark title bar and dark common controls
    bool systemColors;  // high contrast: use the system colours instead of the palette
};
inline Choice choose(bool highContrast) {
    return {&WorkspaceUI::darkPalette, !highContrast, highContrast};
}
inline unsigned long rgb24(unsigned rgb) {  // 0xRRGGBB to a Windows COLORREF (0x00BBGGRR)
    return (unsigned long)((rgb >> 16) & 255) | ((unsigned long)((rgb >> 8) & 255) << 8) |
           ((unsigned long)(rgb & 255) << 16);
}
// A file's size for confirmations: "812 KB", "12.5 MiB".
inline std::wstring sizeLabel(unsigned long long bytes) {
    wchar_t text[32];
    if (bytes < 1024ull * 1024ull)
        swprintf(text, 32, L"%llu KB", (bytes + 1023ull) / 1024ull);
    else
        swprintf(text, 32, L"%.1f MiB", (double)bytes / (1024.0 * 1024.0));
    return text;
}
#ifdef _WIN32
inline bool highContrastOn() {
    HIGHCONTRASTW contrast{};
    contrast.cbSize = sizeof(contrast);
    return SystemParametersInfoW(SPI_GETHIGHCONTRAST, sizeof(contrast), &contrast, 0) &&
           (contrast.dwFlags & HCF_HIGHCONTRASTON);
}
#endif
}  // namespace sharescreen::theme
