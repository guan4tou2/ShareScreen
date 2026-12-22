#pragma once
namespace editor {
struct Panel{int x,y,w,h;std::wstring label;RECT box;};
static std::vector<Panel> panels;
static std::string context;
static int drag=-1;
static POINT anchor,delta;
static double scale;
static HWND active;
static bool load(const std::string& response){
    if(!field(response,"error").empty()){result(response);return false;}
    std::vector<Panel> next;
    for(int i=0;i<8;i++){
        Panel p{};
        std::istringstream in(field(response,("rect"+std::to_string(i)).c_str()));
        if(!(in>>p.x>>p.y>>p.w>>p.h))break;
        p.label=wide(field(response,("name"+std::to_string(i)).c_str()));
        next.push_back(p);
    }
    if(next.size()<2)return false;
    panels=next;
    context=",\"token\":"+quote(field(response,"token"))+",\"revision\":"+quote(field(response,"revision"));
    return true;
}
static std::string draft(){
    auto s=context+",\"positions\":[";
    for(auto&p:panels)s+="["+std::to_string(p.x)+","+std::to_string(p.y)+"],";
    s.back()=']';return s;
}
static LRESULT CALLBACK proc(HWND h,UINT msg,WPARAM wp,LPARAM lp){
    POINT pt{GET_X_LPARAM(lp),GET_Y_LPARAM(lp)};
    switch(msg){
    case WM_CREATE:{
        for(int i=0;i<2;i++){
            HWND b=CreateWindowW(L"BUTTON",i?L"取消":L"送到 Mac 確認",WS_CHILD|WS_VISIBLE|WS_TABSTOP,S(396+i*150),S(418),S(142),S(34),h,(HMENU)(INT_PTR)(i+1),nullptr,nullptr);
            SendMessageW(b,WM_SETFONT,(WPARAM)font,TRUE);
        }
        return 0;
    }
    case WM_PAINT:{
        PAINTSTRUCT ps;auto dc=BeginPaint(h,&ps);
        auto old=SelectObject(dc,font);SetBkMode(dc,TRANSPARENT);
        RECT info{S(20),S(12),S(700),S(48)};
        DrawTextW(dc,L"拖曳螢幕，放開時自動吸附。送出後由 Mac 確認套用。",-1,&info,DT_SINGLELINE|DT_VCENTER);
        int x=panels[0].x,y=panels[0].y,r=x,b=y;
        for(auto&p:panels){x=std::min(x,p.x);y=std::min(y,p.y);r=std::max(r,p.x+p.w);b=std::max(b,p.y+p.h);}
        scale=std::min(double(S(640))/(r-x),double(S(320))/(b-y));
        for(int i=0;i<(int)panels.size();i++){
            auto&p=panels[i];
            int a=S(360)+int((p.x-(x+r)/2.)*scale),t=S(225)+int((p.y-(y+b)/2.)*scale);
            p.box={a,t,a+int(scale*p.w),t+int(scale*p.h)};
            RECT box=p.box;if(i==drag)OffsetRect(&box,delta.x,delta.y);
            FillRect(dc,&box,GetSysColorBrush(i==drag?COLOR_HIGHLIGHT:COLOR_BTNFACE));
            FrameRect(dc,&box,GetSysColorBrush(COLOR_HIGHLIGHT));
            SetTextColor(dc,GetSysColor(i==drag?COLOR_HIGHLIGHTTEXT:COLOR_BTNTEXT));
            DrawTextW(dc,p.label.c_str(),-1,&box,DT_CENTER|DT_VCENTER|DT_SINGLELINE|DT_END_ELLIPSIS|DT_NOPREFIX);
        }
        SelectObject(dc,old);EndPaint(h,&ps);return 0;
    }
    case WM_LBUTTONDOWN:
        for(int i=0;i<(int)panels.size();i++)if(PtInRect(&panels[i].box,pt)){
            anchor=pt;delta={};drag=i;SetCapture(h);break;
        }
        return 0;
    case WM_MOUSEMOVE:
        if(drag>=0){delta={pt.x-anchor.x,pt.y-anchor.y};InvalidateRect(h,nullptr,TRUE);}
        return 0;
    case WM_LBUTTONUP:
        if(drag>=0){
            int index=drag;drag=-1;ReleaseCapture();
            if(pt.x!=anchor.x||pt.y!=anchor.y){
                auto reply=call("{\"op\":\"layout_drag\""+draft()+",\"index\":"+std::to_string(index)+",\"dx\":"+std::to_string(int((pt.x-anchor.x)/scale))+",\"dy\":"+std::to_string(int((pt.y-anchor.y)/scale))+",\"radius\":"+std::to_string(int(S(12)/scale))+"}");
                if(!load(reply))MessageBoxW(h,wide(field(reply,"error")).c_str(),L"無法移動",MB_OK);
            }
            InvalidateRect(h,nullptr,TRUE);
        }
        return 0;
    case WM_CAPTURECHANGED: drag=-1;InvalidateRect(h,nullptr,TRUE);return 0;
    case WM_COMMAND:
        if(LOWORD(wp)==1){
            auto reply=call("{\"op\":\"workspace\",\"action\":5"+draft()+"}");
            if(!field(reply,"error").empty()){MessageBoxW(h,wide(field(reply,"error")).c_str(),L"無法送出",MB_OK);return 0;}
            result(reply);
        }
        DestroyWindow(h);return 0;
    case WM_DESTROY:active=nullptr;drag=-1;panels.clear();return 0;
    }
    return DefWindowProcW(h,msg,wp,lp);
}
}
static void editScreens(){
    if(editor::active){SetForegroundWindow(editor::active);return;}
    if(!editor::load(call(R"({"op":"layout_read"})")))return;
    WNDCLASSW c{};c.hInstance=GetModuleHandleW(nullptr);c.hCursor=LoadCursor(nullptr,IDC_ARROW);
    c.lpfnWndProc=editor::proc;c.hbrBackground=GetSysColorBrush(COLOR_WINDOW);c.lpszClassName=L"ShareScreenLayout";
    RegisterClassW(&c);
    editor::active=CreateWindowW(c.lpszClassName,L"螢幕排列",WS_VISIBLE|WS_CAPTION|WS_SYSMENU,CW_USEDEFAULT,CW_USEDEFAULT,S(740),S(520),window,nullptr,c.hInstance,nullptr);
}
