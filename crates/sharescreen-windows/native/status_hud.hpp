#pragma once
// A short status capsule at the top of the primary screen, as on the Mac. It never takes the
// focus and lets every click through (WS_EX_NOACTIVATE | WS_EX_TRANSPARENT), so it cannot
// interfere with the controller window or the receiver. It appears without animation.
#include <windows.h>
#include <string>

namespace sharescreen::hud {

constexpr UINT_PTR hideTimer = 0x5348; // "SH"
constexpr UINT shownMillis = 1500;

// The setting lives in HKCU\Software\ShareScreen\StatusHud (DWORD, absent means on).
inline bool enabled() {
    DWORD value = 1, size = sizeof(value);
    if (RegGetValueW(HKEY_CURRENT_USER, L"Software\\ShareScreen", L"StatusHud", RRF_RT_REG_DWORD, nullptr, &value,
                     &size) != ERROR_SUCCESS)
        return true;
    return value != 0;
}
inline bool setEnabled(bool on) {
    DWORD value = on ? 1 : 0;
    return RegSetKeyValueW(HKEY_CURRENT_USER, L"Software\\ShareScreen", L"StatusHud", REG_DWORD, &value,
                           sizeof(value)) == ERROR_SUCCESS;
}

struct State {
    HWND window = nullptr;
    HFONT font = nullptr;
    COLORREF fill = RGB(32, 33, 36), ink = RGB(255, 255, 255);
    std::wstring text;
};
inline State& state() {
    static State s;
    return s;
}

inline LRESULT CALLBACK proc(HWND h, UINT msg, WPARAM wp, LPARAM lp) {
    auto& s = state();
    if (msg == WM_TIMER && wp == hideTimer) {
        KillTimer(h, hideTimer);
        ShowWindow(h, SW_HIDE);
        return 0;
    }
    if (msg == WM_NCHITTEST) return HTTRANSPARENT;
    if (msg == WM_MOUSEACTIVATE) return MA_NOACTIVATE;
    if (msg == WM_PAINT) {
        PAINTSTRUCT ps{};
        HDC dc = BeginPaint(h, &ps);
        RECT r{};
        GetClientRect(h, &r);
        HBRUSH fill = CreateSolidBrush(s.fill);
        FillRect(dc, &r, fill);
        DeleteObject(fill);
        SetBkMode(dc, TRANSPARENT);
        SetTextColor(dc, s.ink);
        HGDIOBJ old = s.font ? SelectObject(dc, s.font) : nullptr;
        DrawTextW(dc, s.text.c_str(), -1, &r, DT_CENTER | DT_VCENTER | DT_SINGLELINE | DT_NOPREFIX);
        if (old) SelectObject(dc, old);
        EndPaint(h, &ps);
        return 0;
    }
    return DefWindowProcW(h, msg, wp, lp);
}

// Shows `text` for 1.5 s. `dpi` sizes the capsule; `font` is the caller's body font.
inline void show(const std::wstring& text, UINT dpi, HFONT font, COLORREF fill, COLORREF ink) {
    if (text.empty() || !enabled()) return;
    auto& s = state();
    if (!s.window) {
        WNDCLASSW c{};
        c.lpfnWndProc = proc;
        c.hInstance = GetModuleHandleW(nullptr);
        c.lpszClassName = L"ShareScreenStatusHud";
        c.hCursor = LoadCursorW(nullptr, IDC_ARROW);
        RegisterClassW(&c);
        s.window = CreateWindowExW(WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE | WS_EX_TRANSPARENT |
                                       WS_EX_LAYERED,
                                   c.lpszClassName, L"", WS_POPUP, 0, 0, 0, 0, nullptr, nullptr, c.hInstance, nullptr);
        if (!s.window) return;
        SetLayeredWindowAttributes(s.window, 0, 235, LWA_ALPHA);
    }
    s.text = text;
    s.font = font;
    s.fill = fill;
    s.ink = ink;
    auto scale = [&](int v) { return MulDiv(v, dpi ? int(dpi) : 96, 96); };
    HDC dc = GetDC(s.window);
    HGDIOBJ old = font ? SelectObject(dc, font) : nullptr;
    SIZE size{};
    GetTextExtentPoint32W(dc, text.c_str(), int(text.size()), &size);
    if (old) SelectObject(dc, old);
    ReleaseDC(s.window, dc);
    const int width = size.cx + scale(48), height = scale(40);
    // Top centre of the primary screen's work area, clear of a top taskbar.
    MONITORINFO info{};
    info.cbSize = sizeof(info);
    GetMonitorInfoW(MonitorFromPoint(POINT{0, 0}, MONITOR_DEFAULTTOPRIMARY), &info);
    const RECT& work = info.rcWork;
    const int x = work.left + (work.right - work.left - width) / 2, y = work.top + scale(48);
    SetWindowRgn(s.window, CreateRoundRectRgn(0, 0, width + 1, height + 1, height, height), FALSE);
    SetWindowPos(s.window, HWND_TOPMOST, x, y, width, height, SWP_NOACTIVATE | SWP_SHOWWINDOW);
    InvalidateRect(s.window, nullptr, TRUE);
    SetTimer(s.window, hideTimer, shownMillis, nullptr);
}

inline void destroy() {
    auto& s = state();
    if (s.window) DestroyWindow(s.window);
    s.window = nullptr;
}

} // namespace sharescreen::hud
