#pragma once
// The paste window (0.15): while files copied on the Mac arrive for a paste here, or files
// copied here leave for a paste on the Mac, a small window at the bottom right of the primary
// screen shows the progress and a 取消 button; after a failure it shows the reason and 關閉.
// It stays on top and never takes the focus (WS_EX_NOACTIVATE, MA_NOACTIVATE), so the paste
// target keeps the keyboard. It appears and changes without animation.
#include <windows.h>
#include <string>

namespace sharescreen::pastepanel {

struct Model {
    std::wstring title, detail;
    double fraction = -1; // below 0: no progress bar
    bool failed = false;  // the button closes instead of cancelling
    bool operator==(const Model& o) const {
        return title == o.title && detail == o.detail && fraction == o.fraction && failed == o.failed;
    }
};
struct Look {
    HFONT body = nullptr, head = nullptr;
    COLORREF fill = RGB(32, 33, 36), ink = RGB(255, 255, 255), muted = RGB(170, 170, 170),
             track = RGB(70, 72, 76), accent = RGB(64, 128, 255), line = RGB(90, 92, 96);
    bool operator==(const Look& o) const {
        return body == o.body && head == o.head && fill == o.fill && ink == o.ink && muted == o.muted &&
               track == o.track && accent == o.accent && line == o.line;
    }
};
using Action = void (*)();

// Sizes in 96-dpi pixels.
constexpr int width = 340, height = 118, pad = 16, buttonW = 76, buttonH = 30;

struct State {
    HWND window = nullptr;
    Model model;
    Look look;
    UINT dpi = 96;
    Action action = nullptr;
    bool hover = false, pressed = false;
};
inline State& state() {
    static State s;
    return s;
}
inline int scaled(int v) { return MulDiv(v, int(state().dpi ? state().dpi : 96), 96); }
inline RECT buttonRect() {
    const int w = scaled(width), h = scaled(height);
    return RECT{w - scaled(pad + buttonW), h - scaled(pad + buttonH), w - scaled(pad), h - scaled(pad)};
}

inline void paint(HDC dc, const RECT& client) {
    auto& s = state();
    const auto& look = s.look;
    HBRUSH fill = CreateSolidBrush(look.fill);
    FillRect(dc, &client, fill);
    DeleteObject(fill);
    HBRUSH edge = CreateSolidBrush(look.line);
    FrameRect(dc, &client, edge);
    DeleteObject(edge);
    SetBkMode(dc, TRANSPARENT);
    const int left = scaled(pad), right = client.right - scaled(pad);
    HGDIOBJ old = SelectObject(dc, look.head ? look.head : GetStockObject(DEFAULT_GUI_FONT));
    SetTextColor(dc, look.ink);
    RECT title{left, scaled(pad), right, scaled(pad + 22)};
    DrawTextW(dc, s.model.title.c_str(), -1, &title, DT_LEFT | DT_SINGLELINE | DT_VCENTER | DT_NOPREFIX | DT_END_ELLIPSIS);
    SelectObject(dc, look.body ? look.body : GetStockObject(DEFAULT_GUI_FONT));
    const RECT button = buttonRect();
    int detailTop = scaled(48);
    if (!s.model.failed && s.model.fraction >= 0) {
        const int barTop = scaled(48), barBottom = scaled(54), radius = scaled(6);
        HPEN none = (HPEN)GetStockObject(NULL_PEN);
        HGDIOBJ oldPen = SelectObject(dc, none);
        HBRUSH track = CreateSolidBrush(look.track);
        HGDIOBJ oldBrush = SelectObject(dc, track);
        RoundRect(dc, left, barTop, right, barBottom, radius, radius);
        const double f = s.model.fraction > 1 ? 1 : s.model.fraction;
        const int done = left + int((right - left) * f);
        if (done > left + radius / 2) {
            HBRUSH accent = CreateSolidBrush(look.accent);
            SelectObject(dc, accent);
            RoundRect(dc, left, barTop, done, barBottom, radius, radius);
            SelectObject(dc, track);
            DeleteObject(accent);
        }
        SelectObject(dc, oldBrush);
        SelectObject(dc, oldPen);
        DeleteObject(track);
        detailTop = scaled(62);
    }
    SetTextColor(dc, look.muted);
    RECT detail{left, detailTop, button.left - scaled(8), button.bottom};
    DrawTextW(dc, s.model.detail.c_str(), -1, &detail, DT_LEFT | DT_WORDBREAK | DT_NOPREFIX | DT_END_ELLIPSIS);
    // The button: a neutral fill that darkens on hover, the same as the manager's buttons.
    HBRUSH face = CreateSolidBrush(s.hover ? look.line : look.track);
    HPEN outline = CreatePen(PS_SOLID, 1, look.line);
    HGDIOBJ oldBrush = SelectObject(dc, face);
    HGDIOBJ oldPen = SelectObject(dc, outline);
    RoundRect(dc, button.left, button.top, button.right, button.bottom, scaled(8), scaled(8));
    SelectObject(dc, oldBrush);
    SelectObject(dc, oldPen);
    DeleteObject(face);
    DeleteObject(outline);
    SetTextColor(dc, look.ink);
    RECT label = button;
    DrawTextW(dc, s.model.failed ? L"關閉" : L"取消", -1, &label, DT_CENTER | DT_VCENTER | DT_SINGLELINE | DT_NOPREFIX);
    SelectObject(dc, old);
}

inline LRESULT CALLBACK proc(HWND h, UINT msg, WPARAM wp, LPARAM lp) {
    auto& s = state();
    const POINT at{(short)LOWORD(lp), (short)HIWORD(lp)};
    if (msg == WM_MOUSEACTIVATE) return MA_NOACTIVATE;
    if (msg == WM_MOUSEMOVE) {
        const RECT b = buttonRect();
        const bool over = PtInRect(&b, at) != 0;
        if (over != s.hover) {
            s.hover = over;
            InvalidateRect(h, nullptr, FALSE);
        }
        TRACKMOUSEEVENT track{sizeof(track), TME_LEAVE, h, 0};
        TrackMouseEvent(&track);
        return 0;
    }
    if (msg == WM_MOUSELEAVE) {
        s.hover = s.pressed = false;
        InvalidateRect(h, nullptr, FALSE);
        return 0;
    }
    if (msg == WM_LBUTTONDOWN) {
        const RECT b = buttonRect();
        s.pressed = PtInRect(&b, at) != 0;
        return 0;
    }
    if (msg == WM_LBUTTONUP) {
        const RECT b = buttonRect();
        const bool click = s.pressed && PtInRect(&b, at);
        s.pressed = false;
        if (click && s.action) s.action();
        return 0;
    }
    if (msg == WM_PAINT) {
        PAINTSTRUCT ps{};
        HDC dc = BeginPaint(h, &ps);
        RECT r{};
        GetClientRect(h, &r);
        // Paint off screen so a progress step does not flicker.
        HDC memory = CreateCompatibleDC(dc);
        HBITMAP bitmap = CreateCompatibleBitmap(dc, r.right, r.bottom);
        HGDIOBJ oldBitmap = SelectObject(memory, bitmap);
        paint(memory, r);
        BitBlt(dc, 0, 0, r.right, r.bottom, memory, 0, 0, SRCCOPY);
        SelectObject(memory, oldBitmap);
        DeleteObject(bitmap);
        DeleteDC(memory);
        EndPaint(h, &ps);
        return 0;
    }
    if (msg == WM_ERASEBKGND) return 1;
    return DefWindowProcW(h, msg, wp, lp);
}

// Shows or updates the window. `action` runs on 取消 or 關閉, on the UI thread.
inline void show(const Model& model, const Look& look, UINT dpi, Action action) {
    auto& s = state();
    if (!s.window) {
        WNDCLASSW c{};
        c.lpfnWndProc = proc;
        c.hInstance = GetModuleHandleW(nullptr);
        c.lpszClassName = L"ShareScreenPastePanel";
        c.hCursor = LoadCursorW(nullptr, IDC_ARROW);
        RegisterClassW(&c);
        s.window = CreateWindowExW(WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE, c.lpszClassName, L"",
                                   WS_POPUP, 0, 0, 0, 0, nullptr, nullptr, c.hInstance, nullptr);
        if (!s.window) return;
        // Rounded corners where Windows 11 offers them; Windows 10 keeps square ones.
        if (auto dll = LoadLibraryExW(L"dwmapi.dll", nullptr, LOAD_LIBRARY_SEARCH_SYSTEM32)) {
            using SetAttribute = HRESULT(WINAPI*)(HWND, DWORD, LPCVOID, DWORD);
            const DWORD round = 2; // DWMWCP_ROUND
            if (auto set = (SetAttribute)GetProcAddress(dll, "DwmSetWindowAttribute"))
                set(s.window, 33 /* DWMWA_WINDOW_CORNER_PREFERENCE */, &round, sizeof(round));
            FreeLibrary(dll);
        }
    }
    s.action = action;
    const bool visible = IsWindowVisible(s.window) != 0;
    if (visible && s.model == model && s.look == look && s.dpi == dpi) return;
    s.model = model;
    s.look = look;
    s.dpi = dpi ? dpi : 96;
    // Screen readers name the window by its title.
    SetWindowTextW(s.window, (model.title + L"。" + model.detail).c_str());
    MONITORINFO info{};
    info.cbSize = sizeof(info);
    GetMonitorInfoW(MonitorFromPoint(POINT{0, 0}, MONITOR_DEFAULTTOPRIMARY), &info);
    const RECT& work = info.rcWork;
    const int w = scaled(width), h = scaled(height);
    SetWindowPos(s.window, HWND_TOPMOST, work.right - w - scaled(16), work.bottom - h - scaled(16), w, h,
                 SWP_NOACTIVATE | SWP_SHOWWINDOW);
    InvalidateRect(s.window, nullptr, FALSE);
}

inline void hide() {
    auto& s = state();
    if (s.window && IsWindowVisible(s.window)) ShowWindow(s.window, SW_HIDE);
    s.hover = s.pressed = false;
}

inline void destroy() {
    auto& s = state();
    if (s.window) DestroyWindow(s.window);
    s.window = nullptr;
}

} // namespace sharescreen::pastepanel
