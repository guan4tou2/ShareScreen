#pragma once
// Flow layout for the manager window (0.15): rows and columns are computed from heights,
// widths and gaps in 96-DPI units, then scaled, instead of hand-typed pixel positions.
#include <initializer_list>
#include <vector>
namespace sharescreen::layout {
// The same rounding as MulDiv(value, dpi, 96).
inline int scale(int value, unsigned dpi) {
    const long long product = (long long)value * (long long)dpi;
    return (int)(product >= 0 ? (product + 48) / 96 : -((-product + 48) / 96));
}
struct Item {
    int height;
    int gapAfter;
};
// Tops of items placed one under another from `start`, and where the stack ends.
struct Column {
    std::vector<int> tops;
    int end = 0;
};
inline Column vstack(int start, std::initializer_list<Item> items) {
    Column column;
    int at = start;
    for (const auto& item : items) {
        column.tops.push_back(at);
        at += item.height + item.gapAfter;
    }
    column.end = at;
    return column;
}
struct Span {
    int x, width;
};
// `count` equal columns across `width` from `left`, `gap` apart; the last one takes the
// rounding remainder so the row always ends exactly at `left + width`.
inline std::vector<Span> hstack(int left, int width, int gap, int count) {
    std::vector<Span> spans;
    if (count <= 0) return spans;
    const int span = width + gap;
    for (int i = 0; i < count; ++i) {
        const int x = left + span * i / count;
        const int next = left + span * (i + 1) / count;
        spans.push_back({x, next - x - gap});
    }
    return spans;
}
// The settings page: General, Input, Display, Files, Diagnostics and About cards, in 96-DPI units.
// Display holds only its note: "設定延伸桌面…" lives on Screens.
enum SettingsSection { settingsGeneral, settingsInput, settingsDisplay, settingsFiles, settingsDiag, settingsAbout, settingsCount };
inline constexpr int settingsCardHeight[settingsCount] = {150, 365, 104, 186, 182, 118};
inline const Column& settingsColumn() {
    static const Column column = vstack(
        104, {{settingsCardHeight[settingsGeneral], 46},
              {settingsCardHeight[settingsInput], 12},
              {settingsCardHeight[settingsDisplay], 12},
              {settingsCardHeight[settingsFiles], 12},
              {settingsCardHeight[settingsDiag], 12},
              {settingsCardHeight[settingsAbout], 12}});
    return column;
}
inline int settingsTop(SettingsSection section) { return settingsColumn().tops[section]; }
inline int settingsEnd() { return settingsColumn().end; }
// Home, "控制其他電腦" with paired devices and the pairing form closed: the device cards, the
// address switch, the typed address, then the status line.
enum HomeRow { homePeers, homeManual, homeAddress, homeInfo, homeRowCount };
inline constexpr int homeRowHeight[homeRowCount] = {40, 32, 32, 46};
inline const Column& homeColumn() {
    static const Column column = vstack(268, {{homeRowHeight[homePeers], 8},
                                              {homeRowHeight[homeManual], 15},
                                              {homeRowHeight[homeAddress], 11},
                                              {homeRowHeight[homeInfo], 0}});
    return column;
}
inline int homeTop(HomeRow row) { return homeColumn().tops[row]; }
// Without a typed address the status line follows the address switch directly.
inline int homeInfoAutomatic() { return homeTop(homeManual) + homeRowHeight[homeManual] + 10; }
// With the pairing form open, the form takes the top and these follow it.
inline constexpr int homeFormPairToggle = 410, homeFormInfo = 458;
}  // namespace sharescreen::layout
