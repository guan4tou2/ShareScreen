// Focused control surface only. Never installs global input hooks.
#define WIN32_LEAN_AND_MEAN
#define UNICODE
#define NOMINMAX
#include <windows.h>
#include <windowsx.h>
#include <algorithm>
#include <cstdint>
#include "edge_route.hpp"
#include "input_options.hpp"

namespace {
using Callback = int (*)(void*,int,int,int);
struct Pad {
    Callback send;
    void* context;
    int width,height;
    unsigned options=0;
    sharescreen::GainAxis horizontal{},verticalGain{},wheel[2]{};
    bool active=false;
    unsigned buttons=0;
    bool edge=false,transition=false;
    RECT saved{},surface{};
    POINT center{};
    sharescreen::EdgeRoute route{};
    HWND previous=nullptr;
    int strip=-1;
    RECT band{};
    POINT back{};
    bool vertical=false,invite=false, accepted=false;
    void dock(HWND w){
        if(strip>=0){
            SetWindowPos(w,HWND_TOPMOST,band.left,band.top,band.right-band.left,band.bottom-band.top,
                SWP_FRAMECHANGED|SWP_NOACTIVATE|SWP_SHOWWINDOW);
            SetLayeredWindowAttributes(w,0,200,LWA_ALPHA);
            InvalidateRect(w,nullptr,TRUE);
            return;
        }
        SetWindowPos(w,HWND_TOPMOST,surface.right-4,surface.top,4,surface.bottom-surface.top,
            SWP_FRAMECHANGED|SWP_NOACTIVATE|SWP_SHOWWINDOW);
        SetLayeredWindowAttributes(w,0,200,LWA_ALPHA);
        InvalidateRect(w,nullptr,TRUE);
    }
    void toggle(HWND w){
        if(strip>=0){PostMessageW(w,WM_CLOSE,0,0);return;}
        if(active||transition)return;
        if(edge){
            edge=false;
            SetWindowLongPtrW(w,GWL_EXSTYLE,GetWindowLongPtrW(w,GWL_EXSTYLE)&~WS_EX_LAYERED);
            SetWindowLongPtrW(w,GWL_STYLE,WS_OVERLAPPEDWINDOW|WS_VISIBLE);
            SetWindowPos(w,HWND_NOTOPMOST,saved.left,saved.top,saved.right-saved.left,saved.bottom-saved.top,SWP_FRAMECHANGED);
            return;
        }
        MONITORINFO mi{};mi.cbSize=sizeof(mi);
        if(!GetMonitorInfoW(MonitorFromWindow(w,MONITOR_DEFAULTTONEAREST),&mi))return;
        RECT r=mi.rcMonitor;
        // Never cover a local Windows seam.
        for(int y=r.top;y<r.bottom;y++){
            if(MonitorFromPoint(POINT{r.right,y},MONITOR_DEFAULTTONULL)){
                MessageBoxW(w,L"右側還有本機螢幕。請先將控制視窗移至最右側螢幕。",L"ShareScreen",MB_OK);
                return;
            }
        }
        if(!GetWindowRect(w,&saved))return;
        surface=r;edge=true;
        SetWindowLongPtrW(w,GWL_STYLE,WS_POPUP|WS_VISIBLE);
        SetWindowLongPtrW(w,GWL_EXSTYLE,GetWindowLongPtrW(w,GWL_EXSTYLE)|WS_EX_LAYERED);
        dock(w);
    }
    void enter(HWND w){
        if(strip>=0&&!send(context,11,0,0))return;
        if(!edge||active||transition||GetAsyncKeyState(VK_LBUTTON)<0||GetAsyncKeyState(VK_RBUTTON)<0)return;
        POINT pt{};
        if(!GetCursorPos(&pt)||WindowFromPoint(pt)!=w)return;
        previous=GetForegroundWindow();
        if(previous!=w&&!SetForegroundWindow(w))return;
        SetFocus(w);
        if(GetForegroundWindow()!=w||GetFocus()!=w)return;
        back={std::clamp(pt.x,surface.left+12,surface.right-13),std::clamp(pt.y,surface.top+12,surface.bottom-13)};
        route.enter(pt.y-surface.top,surface.bottom-surface.top,height);
        center={(surface.left+surface.right)/2,(surface.top+surface.bottom)/2};
        transition=true;
        if(!SetWindowPos(w,HWND_TOPMOST,surface.left,surface.top,surface.right-surface.left,surface.bottom-surface.top,SWP_NOACTIVATE)
           ||!SetLayeredWindowAttributes(w,0,16,LWA_ALPHA)){
            transition=false;toggle(w);return;
        }
        horizontal={};verticalGain={};wheel[0]={};wheel[1]={};
        options=sharescreen::inputOptions.load();
        active=true;
        if(strip>=0)SetTimer(w,1,16,nullptr);
        SetCursor(nullptr);
        bool ok=SetCursorPos(center.x,center.y)&&(strip>=0?
            emit(w,5,strip,vertical ? pt.y-surface.top:pt.x-surface.left)
            :emit(w,1,route.x,route.y));
        transition=false;
        if(!ok)pause(w);
    }
    bool emit(HWND window,int kind,int a=0,int b=0){
        if(send(context,kind,a,b))return true;
        PostMessageW(window,WM_CLOSE,0,0);
        return false;
    }
    void pause(HWND window){
        if(!active)return;
        active=false;
        if(strip>=0)SetTimer(window,1,200,nullptr);
        transition=true;
        buttons=0;
        if(GetCapture()==window)ReleaseCapture();
        emit(window,0);
        if(edge){
            dock(window);
            SetCursor(LoadCursorW(nullptr,IDC_ARROW));
            if(strip>=0)SetCursorPos(back.x,back.y);
            else SetCursorPos(surface.right-24,surface.top+route.map(route.y,height,surface.bottom-surface.top));
            if(GetForegroundWindow()==window&&previous&&previous!=window&&IsWindow(previous))SetForegroundWindow(previous);
        }
        transition=false;
        InvalidateRect(window,nullptr,TRUE);
    }
    bool move(HWND window,int x,int y){
        if(edge){
            if(transition)return false;
            POINT pos{};
            if(!GetCursorPos(&pos)){pause(window);return false;}
            int dx=pos.x-center.x,dy=pos.y-center.y;
            if(!dx&&!dy)return true;
            auto gain=sharescreen::gains.load()&255;
            dx=horizontal.apply(sharescreen::edgeDelta(dx,options),gain,10);
            dy=verticalGain.apply(sharescreen::edgeDelta(dy,options),gain,10);
            if(!dx&&!dy){
                if(SetCursorPos(center.x,center.y))return true;
                pause(window);return false;
            }
            if(strip>=0){
                if(!SetCursorPos(center.x,center.y)){pause(window);return false;}
                return emit(window,1,dx,dy);
            }
            if(!route.move(dx,dy,width,height,buttons!=0)||!SetCursorPos(center.x,center.y)){
                pause(window);return false;
            }
            return emit(window,1,route.x,route.y);
        }
        RECT r{};
        if(!GetClientRect(window,&r)||r.right<=1||r.bottom<=1)return false;
        return emit(window,1,MulDiv(std::clamp(x,0,int(r.right)-1),width-1,r.right-1),
                    MulDiv(std::clamp(y,0,int(r.bottom)-1),height-1,r.bottom-1));
    }
};

LRESULT CALLBACK procedure(HWND w,UINT msg,WPARAM key,LPARAM l){
    if(msg==WM_NCCREATE)SetWindowLongPtrW(w,GWLP_USERDATA,(LONG_PTR)((CREATESTRUCTW*)l)->lpCreateParams);
    auto* p=(Pad*)GetWindowLongPtrW(w,GWLP_USERDATA);
    if(!p)return DefWindowProcW(w,msg,key,l);
    if(p->strip>=0||p->invite){
        if(msg==WM_TIMER){
            if(!p->active&&!p->invite){
                if(!p->send(p->context,11,0,0))PostMessageW(w,WM_CLOSE,0,0);
            }
            else {
                int state=p->send(p->context,8,0,0);
                if(!state)PostMessageW(w,WM_CLOSE,0,0);
                else if(state>1){
                    p->pause(w);
                    if(state==3)SetCursorPos(p->send(p->context,9,0,0),p->send(p->context,10,0,0));
                }
            }
            if(p->active&&(GetForegroundWindow()!=w||GetFocus()!=w))p->pause(w);
            return 0;
        }
        if(msg==WM_DISPLAYCHANGE){PostMessageW(w,WM_CLOSE,0,0);return 0;}
        if((msg>=WM_MOUSEFIRST&&msg<=WM_MOUSELAST)||(msg>=WM_KEYFIRST&&msg<=WM_KEYLAST)){
            if(GetMessageExtraInfo()==0x53534352)return 0;
            if(msg==WM_KEYDOWN&&key==VK_ESCAPE){PostMessageW(w,WM_CLOSE,0,0);return 0;}
            if(p->invite){
                if(msg==WM_LBUTTONDOWN&&GetForegroundWindow()==w)p->buttons=1;
                if(msg==WM_LBUTTONUP&&p->buttons&&GetForegroundWindow()==w)p->accepted=true;
                return 0;
            }
            if(p->active&&GetFocus()!=w){p->pause(w);return 0;}
        }
    }
    switch(msg){
    case WM_CREATE:return SetTimer(w,1,200,nullptr)?0:-1;
    case WM_TIMER:p->emit(w,5);if(p->active&&GetForegroundWindow()!=w)p->pause(w);return 0;
    case WM_DISPLAYCHANGE:if(p->edge){p->pause(w);p->toggle(w);}return 0;
    case WM_SETCURSOR:if(p->edge&&p->active){SetCursor(nullptr);return TRUE;}break;
    case WM_LBUTTONUP:if(p->edge&&!p->active){p->enter(w);return 0;}break;
    case WM_RBUTTONDOWN:if(p->edge&&!p->active){p->toggle(w);return 0;}break;
    case WM_MOUSEMOVE:if(p->edge&&!p->active){p->enter(w);return 0;}break;
    case WM_KEYDOWN:
        if(key==VK_F8&&!p->active&&!(l&(1L<<30))){p->toggle(w);return 0;}
        if(key==VK_ESCAPE&&p->edge){p->pause(w);p->toggle(w);return 0;}
        break;
    case WM_KILLFOCUS:case WM_CANCELMODE:if(p->invite)p->buttons=0;p->pause(w);return 0;
    case WM_CAPTURECHANGED:if(p->buttons)p->pause(w);return 0;
    case WM_DESTROY:p->pause(w);KillTimer(w,1);PostQuitMessage(0);return 0;
    case WM_PAINT:{
        PAINTSTRUCT paint{};
        HDC dc=BeginPaint(w,&paint);
        RECT r;GetClientRect(w,&r);
        if(p->edge){
            HBRUSH brush=CreateSolidBrush(RGB(18,136,232));
            FillRect(dc,&r,brush);DeleteObject(brush);EndPaint(w,&paint);return 0;
        }
        SetBkMode(dc,TRANSPARENT);
        DrawTextW(dc,p->invite?L"按一下允許本次鍵鼠跨到對方。移到藍邊進入，Esc 結束，關閉即拒絕。":p->active?L"正在控制對方主螢幕。移出或按 Esc 暫停，關閉即結束。":
            L"點擊開始控制。F8 啟用右側跨屏，右鍵藍邊或按 Esc 退出。",-1,&r,DT_SINGLELINE|DT_CENTER|DT_VCENTER);
        EndPaint(w,&paint);return 0;
    }
    case WM_LBUTTONDOWN:
        if(p->edge&&!p->active){p->enter(w);return 0;}
        if(!p->active && GetForegroundWindow()==w){
            SetFocus(w);
            p->options=sharescreen::inputOptions.load();
            p->active=p->move(w,GET_X_LPARAM(l),GET_Y_LPARAM(l));
            InvalidateRect(w,nullptr,TRUE);
            return 0; // The click granting focus is never forwarded.
        }
        break;
    }
    if(!p->active || GetForegroundWindow()!=w)return DefWindowProcW(w,msg,key,l);
    switch(msg){
    case WM_MOUSEMOVE:{
        TRACKMOUSEEVENT track{sizeof(TRACKMOUSEEVENT),TME_LEAVE,w,0};
        TrackMouseEvent(&track);
        p->move(w,GET_X_LPARAM(l),GET_Y_LPARAM(l));return 0;
    }
    case WM_MOUSELEAVE:if(!p->edge&&!p->buttons)p->pause(w);return 0;
    case WM_LBUTTONDOWN: case WM_LBUTTONUP: case WM_RBUTTONDOWN: case WM_RBUTTONUP:{
        bool down=msg==WM_LBUTTONDOWN||msg==WM_RBUTTONDOWN;
        int right=msg==WM_RBUTTONDOWN||msg==WM_RBUTTONUP;
        unsigned bit=1u<<right;
        if(!down && !(p->buttons&bit))return 0;
        if(!p->move(w,GET_X_LPARAM(l),GET_Y_LPARAM(l)))return 0;
        if(down){p->buttons|=bit;SetCapture(w);}else p->buttons&=~bit;
        p->emit(w,2,right,down);
        if(!p->buttons&&GetCapture()==w){
            ReleaseCapture();
            RECT bounds{};GetClientRect(w,&bounds);
            if(!p->edge&&!PtInRect(&bounds,POINT{GET_X_LPARAM(l),GET_Y_LPARAM(l)}))p->pause(w);
        }
        return 0;
    }
    case WM_MOUSEWHEEL:case WM_MOUSEHWHEEL:{
        int axis=msg==WM_MOUSEHWHEEL;
        int delta=p->wheel[axis].apply(sharescreen::wheelDelta(GET_WHEEL_DELTA_WPARAM(key),p->options),sharescreen::gains.load()>>8,20);
        if(delta)p->emit(w,4,axis,delta);
        return 0;
    }
    case WM_KEYDOWN:case WM_KEYUP:case WM_SYSKEYDOWN:case WM_SYSKEYUP:{
        if(key==VK_ESCAPE){p->pause(w);return 0;}
        if(key==VK_F4 && (l&(1L<<29)))return DefWindowProcW(w,msg,key,l);
        if(key>=1&&key<=254)p->emit(w,3,sharescreen::remoteKey((int)key,p->options),msg==WM_KEYDOWN||msg==WM_SYSKEYDOWN);
        return 0;
    }
    }
    return DefWindowProcW(w,msg,key,l);
}
}
extern "C" void ss_control_pad(void* context,Callback send,int width,int height){
    WNDCLASSW c{};
    c.lpfnWndProc=procedure;c.hInstance=GetModuleHandleW(nullptr);
    c.hCursor=LoadCursorW(nullptr,IDC_CROSS);c.hbrBackground=(HBRUSH)(COLOR_WINDOW+1);
    c.lpszClassName=L"ShareScreenControlPad";
    if(!RegisterClassW(&c)&&GetLastError()!=ERROR_CLASS_ALREADY_EXISTS)return;
    Pad pad{send,context,width,height};
    HWND w=CreateWindowExW(0,c.lpszClassName,L"ShareScreen 鍵鼠控制",
        WS_OVERLAPPEDWINDOW,CW_USEDEFAULT,CW_USEDEFAULT,820,540,nullptr,nullptr,c.hInstance,&pad);
    if(!w)return;
    ShowWindow(w,SW_SHOWNORMAL);
    MSG msg;
    while(GetMessageW(&msg,nullptr,0,0)>0)DispatchMessageW(&msg);
    if(IsWindow(w))DestroyWindow(w);
}

// Each strip sits on a visible Windows monitor. Activation never installs hooks.
extern "C" void ss_desk_pad(void* context,Callback send,const int* edges,int count){
    if(count<1||count>32)return;
    WNDCLASSW c{};
    c.lpfnWndProc=procedure;c.hInstance=GetModuleHandleW(nullptr);
    c.hCursor=LoadCursorW(nullptr,IDC_ARROW);c.hbrBackground=(HBRUSH)(COLOR_WINDOW+1);
    c.lpszClassName=L"ShareScreenDeskPad";
    if(!RegisterClassW(&c)&&GetLastError()!=ERROR_CLASS_ALREADY_EXISTS)return;
    Pad invite{send,context,0,0};
    invite.invite=true;
    HWND prompt=CreateWindowExW(0,c.lpszClassName,L"ShareScreen 雙向鍵鼠",
        WS_OVERLAPPED|WS_CAPTION|WS_SYSMENU,edges[0]+20,edges[1]+50,670,150,nullptr,nullptr,c.hInstance,&invite);
    if(!prompt)return;
    ShowWindow(prompt,SW_SHOWNORMAL);
    MSG msg;
    while(!invite.accepted&&GetMessageW(&msg,nullptr,0,0)>0)DispatchMessageW(&msg);
    HWND windows[32]{};
    Pad pads[32]{};
    if(invite.accepted&&send(context,6,0,0)){
        ShowWindow(prompt,SW_HIDE);
        KillTimer(prompt,1);
        for(int i=0;i<count;i++){
            auto e=edges+i*7;
            Pad& p=pads[i];
            p.send=send;p.context=context;p.edge=true;p.strip=i;p.vertical=e[4]<2;
            p.surface={e[0],e[1],e[0]+e[2],e[1]+e[3]};
            int x=e[0]+(p.vertical?(e[4]==0?0:e[2]-4):e[5]);
            int y=e[1]+(p.vertical?e[5]:(e[4]==2?0:e[3]-4));
            int width=p.vertical?4:e[6]-e[5],height=p.vertical?e[6]-e[5]:4;
            p.band={x,y,x+width,y+height};
            windows[i]=CreateWindowExW(WS_EX_LAYERED|WS_EX_TOOLWINDOW,c.lpszClassName,L"ShareScreen 跨屏邊緣",
                WS_POPUP,x,y,width,height,nullptr,nullptr,c.hInstance,&p);
            if(!windows[i]){PostQuitMessage(0);break;}
            p.dock(windows[i]);
        }
        while(GetMessageW(&msg,nullptr,0,0)>0)DispatchMessageW(&msg);
    }
    for(HWND window:windows)if(window&&IsWindow(window))DestroyWindow(window);
    if(IsWindow(prompt))DestroyWindow(prompt);
}
