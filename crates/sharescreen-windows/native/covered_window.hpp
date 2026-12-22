#pragma once
#include <algorithm>
#include <cstdint>

namespace sharescreen {
struct WorkRect { int left, top, right, bottom; };

inline bool covered_placement(WorkRect window, WorkRect from, WorkRect to, WorkRect& out) {
    const int width = window.right-window.left, height = window.bottom-window.top;
    const int tw = to.right-to.left, th = to.bottom-to.top;
    if (width<=0 || height<=0 || tw<=0 || th<=0 || from.left>=from.right || from.top>=from.bottom)
        return false;
    const int cx = window.left + width/2, cy = window.top + height/2;
    if (cx<from.left || cx>=from.right || cy<from.top || cy>=from.bottom) return false;
    const int w=std::min(width,tw), h=std::min(height,th);
    const int x=to.left+std::clamp(window.left-from.left,0,tw-w);
    const int y=to.top+std::clamp(window.top-from.top,0,th-h);
    out={x,y,x+w,y+h};
    return true;
}

#ifdef _WIN32
inline WorkRect work_rect(RECT r) { return {int(r.left),int(r.top),int(r.right),int(r.bottom)}; }

struct VisibleMonitor {
    HMONITOR covered;
    HMONITOR best;
    RECT work;
    POINT cursor;
    int priority;
};
inline BOOL CALLBACK choose_visible(HMONITOR monitor,HDC,LPRECT,LPARAM ctx) {
    auto& target=*reinterpret_cast<VisibleMonitor*>(ctx);
    if (monitor==target.covered) return TRUE;
    MONITORINFO info={};
    info.cbSize=sizeof(info);
    if (!GetMonitorInfoW(monitor,&info)) return TRUE;
    const int rank=PtInRect(&info.rcMonitor,target.cursor)?3:((info.dwFlags&MONITORINFOF_PRIMARY)?2:1);
    if (rank>target.priority) {
        target.best=monitor;
        target.work=info.rcWork;
        target.priority=rank;
    }
    return TRUE;
}

// Called only while the receiver actually covers a monitor. Do not enumerate
// background windows or take focus. Async positioning keeps painting independent
// of a busy application on a different GUI thread.
inline void reveal_foreground(HWND receiver,HWND& previous,ULONGLONG& retry) {
    HWND window=GetForegroundWindow();
    const auto now=GetTickCount64();
    if (previous!=window) { previous=window; retry=0; }
    if (!window || window==receiver || now<retry || !IsWindowVisible(receiver)
        || !IsWindowVisible(window) || IsIconic(window) || window==GetShellWindow()
        || window==GetDesktopWindow() || (GetAsyncKeyState(VK_LBUTTON)&0x8000)) return;
    const auto style=GetWindowLongPtrW(window,GWL_STYLE);
    const auto ex=GetWindowLongPtrW(window,GWL_EXSTYLE);
    if ((style&WS_CHILD) || (style&WS_CAPTION)!=WS_CAPTION || (ex&(WS_EX_TOOLWINDOW|WS_EX_NOACTIVATE))) return;
    HMONITOR covered=MonitorFromWindow(receiver,MONITOR_DEFAULTTONULL);
    if (!covered || MonitorFromWindow(window,MONITOR_DEFAULTTONULL)!=covered) return;
    MONITORINFO source={};
    source.cbSize=sizeof(source);
    RECT area={}, overlay={};
    if (!GetMonitorInfoW(covered,&source) || !GetWindowRect(window,&area)
        || !GetWindowRect(receiver,&overlay) || !EqualRect(&source.rcMonitor,&overlay)) return;
    VisibleMonitor dest={};
    dest.covered=covered;
    GetCursorPos(&dest.cursor);
    EnumDisplayMonitors(nullptr,nullptr,choose_visible,reinterpret_cast<LPARAM>(&dest));
    WorkRect next={};
    if (!dest.best || !covered_placement(work_rect(area),work_rect(source.rcMonitor),work_rect(dest.work),next))
        return;
    if (GetForegroundWindow()!=window || !IsWindowVisible(receiver)) return;
    retry=now+1500;
    const bool maximized=IsZoomed(window)!=FALSE;
    const auto flags=SWP_NOACTIVATE|SWP_NOZORDER|SWP_NOOWNERZORDER|SWP_ASYNCWINDOWPOS;
    if (maximized) {
        // Preserve the maximized state and translate the restore rectangle
        // using workspace coordinates (taskbar offsets differ per monitor).
        WINDOWPLACEMENT placement={};
        placement.length=sizeof(placement);
        if (!GetWindowPlacement(window,&placement)) return;
        MONITORINFO visible={};
        visible.cbSize=sizeof(visible);
        if (!GetMonitorInfoW(dest.best,&visible)) return;
        RECT normal=placement.rcNormalPosition;
        OffsetRect(&normal,source.rcWork.left-source.rcMonitor.left,source.rcWork.top-source.rcMonitor.top);
        WorkRect restored={};
        if (!covered_placement(work_rect(normal),work_rect(source.rcMonitor),work_rect(dest.work),restored)) {
            if (MonitorFromRect(&normal,MONITOR_DEFAULTTONULL)!=dest.best) return;
            restored=work_rect(normal);
        }
        placement.rcNormalPosition={restored.left,restored.top,restored.right,restored.bottom};
        OffsetRect(&placement.rcNormalPosition,visible.rcMonitor.left-dest.work.left,visible.rcMonitor.top-dest.work.top);
        placement.flags=WPF_ASYNCWINDOWPLACEMENT;
        placement.ptMaxPosition={-1,-1};
        placement.showCmd=SW_SHOWMAXIMIZED;
        SetWindowPlacement(window,&placement);
    } else {
        SetWindowPos(window,nullptr,next.left,next.top,next.right-next.left,next.bottom-next.top,flags);
    }
}
#endif
}
