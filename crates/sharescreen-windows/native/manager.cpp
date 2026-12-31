#define NOMINMAX
#define WIN32_LEAN_AND_MEAN
#define UNICODE
#define _UNICODE
#include <windows.h>
#include "role_switch.hpp"
#include "workspace_ui.hpp"
#include "phosphor_icons.hpp"
#include "input_options.hpp"
#include <shellapi.h>
#include <shlobj.h>
#include <shobjidl.h>
#include <commdlg.h>
#include <string>
#include <vector>
#include <algorithm>
#include <cmath>
#include <cstring>
#include <sstream>
#include <windowsx.h>
#include <commctrl.h>
#include <objidl.h>
namespace Gdiplus{using std::min;using std::max;}
#include <gdiplus.h>
// MSVC's libraries do not define CLSID_AccPropServices or PROPID_ACC_*; define them here
// (DEFINE_GUID under INITGUID is selectany, so MinGW's own copies do not clash).
#include <initguid.h>
#include <oleacc.h>
#include "connection_model.hpp"
#include "manager_layout.hpp"
#include "manager_rpc.hpp"
#include "status_hud.hpp"
#include "paste_panel.hpp"
#include "manager_theme.hpp"
#include <memory>
using sharescreen::rpc::Action;using sharescreen::rpc::Free;
namespace layout=sharescreen::layout;
#ifndef WM_DPICHANGED
#define WM_DPICHANGED 0x02E0
#endif
static sharescreen::rpc::Client rpc;static HWND window;
// Task 5.2: Rust posts WM_STATE_CHANGED instead of the window asking every second.
static constexpr UINT WM_STATE_CHANGED=WM_APP+3;
static std::atomic<HWND> noticeWindow{nullptr};static sharescreen::rpc::StateNotice stateNotice;
static UINT refreshEvery=0;static UINT dpi=96;
static bool outbound=false;
static constexpr auto optionsPath=L"Software\\ShareScreen";
static void speedSettings(HWND h,int pointer,int scroll,bool save){
    using namespace WorkspaceUI;
    if(pointer<pointerMin||pointer>pointerMax||scroll<scrollMin||scroll>scrollMax){pointer=10;scroll=20;}
    DWORD value=pointer|(scroll<<8);
    sharescreen::gains.store(value);
    SendDlgItemMessageW(h,80,TBM_SETPOS,TRUE,pointer);
    SendDlgItemMessageW(h,81,TBM_SETPOS,TRUE,scroll);
    wchar_t label[64];
    swprintf(label,64,L"%.1f×",pointer/10.0);
    SetDlgItemTextW(h,84,label);
    swprintf(label,64,L"%.2g×",scroll/20.0);
    SetDlgItemTextW(h,85,label);
    InvalidateRect(GetDlgItem(h,150+sharescreen::layout::settingsInput),nullptr,FALSE);  // its summary
    if(save&&RegSetKeyValueW(HKEY_CURRENT_USER,optionsPath,L"ControllerGain",REG_DWORD,&value,sizeof(value))!=ERROR_SUCCESS)
        SetDlgItemTextW(h,86,L"無法儲存，僅本次有效");
}
static unsigned readInputOptions(){
    DWORD flags=0,size=sizeof(flags);
    if(RegGetValueW(HKEY_CURRENT_USER,optionsPath,L"ControllerOptions",RRF_RT_REG_DWORD,nullptr,&flags,&size)!=ERROR_SUCCESS)return 0;
    return flags&7;
}
static HWND out_ip,out_code,out_info,out_peer;
static std::vector<HWND> out_controls;
static bool setup=false,quiet=false,diag=false,tray_hint=false,op_active=false;
// 配對區塊只在配對進行中展開；state_colour 讓狀態列一眼可辨（共享中綠色、需要處理橘色）。
static bool pairing_open=false;static COLORREF state_colour=0;static std::string announced_request,tray_state;
static HFONT font,head,big,title; // 一般／小標（粗體）／配對碼大字／狀態標題，全依視窗 DPI 縮放
// 版面基底座標以 96 DPI 為準（客戶區 760 寬）；relayout() 依目前 DPI 與客戶區重算每位子，
// 視窗>>>可在 760x620 邏輯最小值到 800x640 之間自由調整，裁切風險由最小追蹤尺寸擋下。
// zone 1 的控制項排在配對／進階區塊下方，區塊收合時整組上移（見 block_shift）。
struct Placed{HWND c;int x,y,w,h,bottom,zone;};static std::vector<Placed> placements;static int S(int v){return MulDiv(v,(int)dpi,96);}
// page_title names the open page, like the Mac header; state_label below it says what the connection is doing.
static HWND page_title,state_label,next_label,summary_label,btn_start,btn_stop,btn_refresh,startup,hint_label,pair_title,status_hud;
static HWND peers,btn_revoke;
static std::vector<std::pair<std::wstring,std::wstring>> outCards; // 首頁已配對裝置卡片：名稱、指紋前 8 碼
static HWND pair_code_edit,btn_pair_show,btn_pair_enter,btn_pair_cancel,pair_peer_label,pair_status_label,pair_detail_label,pair_allow,pair_deny,diag_edit;
static HWND details,btn_install,btn_uninstall,btn_close,btn_launch;
static std::vector<HWND> quick_controls;
static std::vector<std::string> peer_fps; // 完整指紋清單，索引對應下拉選單；撤銷一律使用完整指紋
static std::vector<std::string> peer_names; // 對方在 Hello 回報的電腦名稱，索引對應 peer_fps；空字串代表未知
static std::string last_trusted;
static std::string shown_request; // 目前畫面上顯示的待確認要求權杖；允許／拒絕只使用這個值
static std::string call(const std::string& input){return rpc.call(input);}
static std::string utf8(const std::wstring& s){int n=WideCharToMultiByte(CP_UTF8,0,s.c_str(),(int)s.size(),nullptr,0,nullptr,nullptr);std::string out(n,0);if(n)WideCharToMultiByte(CP_UTF8,0,s.c_str(),(int)s.size(),out.data(),n,nullptr,nullptr);return out;}
static std::wstring wide(const std::string& s){int n=MultiByteToWideChar(CP_UTF8,MB_ERR_INVALID_CHARS,s.c_str(),(int)s.size(),nullptr,0);std::wstring out(n,0);if(n)MultiByteToWideChar(CP_UTF8,MB_ERR_INVALID_CHARS,s.c_str(),(int)s.size(),out.data(),n);return out;}
using sharescreen::rpc::quote;
// Top-level members of an agent reply. One reply is parsed once, however many members are read.
using sharescreen::rpc::view;using sharescreen::rpc::field;using sharescreen::rpc::flag;
static std::wstring text(HWND h){int n=GetWindowTextLengthW(h);std::wstring s(n+1,0);GetWindowTextW(h,s.data(),n+1);s.resize(n);return s;}
// 文字沒變就不重設：狀態每秒輪詢一次，重設相同文字會讓標籤每秒閃一下。
static void relayout();
static HWND notice;
static void set(HWND h,const std::string& s){
    auto next=wide(s);
    // A multi-line edit box breaks lines only at "\r\n".
    if(GetWindowLongPtrW(h,GWL_STYLE)&ES_MULTILINE){
        wchar_t cls[8]{};GetClassNameW(h,cls,8);
        if(!lstrcmpiW(cls,L"Edit")){std::wstring lines;for(size_t i=0;i<next.size();i++){if(next[i]==L'\n'&&(i==0||next[i-1]!=L'\r'))lines+=L'\r';lines+=next[i];}next=lines;}
    }
    if(text(h)!=next){
        const bool wasEmpty=text(h).empty();SetWindowTextW(h,next.c_str());
        // The notice row takes room only while it says something.
        if(h==notice&&wasEmpty!=next.empty())relayout();
    }
}
// The reply to "開始共享" stays in the notice only until the receiver reports its own state.
static bool startNotice=false;
// A received file from an older Mac waits; only then do 另存檔案 and 略過 show.
static bool legacyFile=false;
static void result(const std::string& json){auto error=field(json,"error");auto message=field(json,"message");set(notice,error.empty()?message:error);}
// Owner-drawn buttons get no hover state from Windows, so track the pointer per button and
// repaint it on enter and leave: the hover colours of docs/UI_GUIDELINES.md 4.
static HWND hotButton=nullptr;
static LRESULT CALLBACK hoverProc(HWND h,UINT m,WPARAM w,LPARAM l){
    auto old=(WNDPROC)GetPropW(h,L"ShareScreenHover");
    if(m==WM_MOUSEMOVE&&hotButton!=h){
        HWND prev=hotButton;hotButton=h;
        TRACKMOUSEEVENT track{sizeof(track),TME_LEAVE,h,0};TrackMouseEvent(&track);
        if(prev)InvalidateRect(prev,nullptr,FALSE);
        InvalidateRect(h,nullptr,FALSE);
    }
    if(m==WM_MOUSELEAVE&&hotButton==h){hotButton=nullptr;InvalidateRect(h,nullptr,FALSE);}
    if(m==WM_NCDESTROY){if(hotButton==h)hotButton=nullptr;RemovePropW(h,L"ShareScreenHover");SetWindowLongPtrW(h,GWLP_WNDPROC,(LONG_PTR)old);}
    return CallWindowProcW(old,h,m,w,l);
}
static HWND control(const wchar_t* cls,const wchar_t* title,int id,int x,int y,int w,int h,int bottom,DWORD style=0){
    if(!setup&&!wcscmp(cls,L"BUTTON")&&(style&BS_TYPEMASK)==BS_PUSHBUTTON)style|=BS_OWNERDRAW;
    HWND c=CreateWindowExW(wcscmp(cls,L"EDIT")==0&&setup?WS_EX_CLIENTEDGE:0,cls,title,WS_CHILD|WS_VISIBLE|style,x,y,w,h,window,(HMENU)(INT_PTR)id,GetModuleHandleW(nullptr),nullptr);SendMessageW(c,WM_SETFONT,(WPARAM)font,TRUE);
    if(c&&(style&BS_TYPEMASK)==BS_OWNERDRAW&&!wcscmp(cls,L"BUTTON")){SetPropW(c,L"ShareScreenHover",(HANDLE)GetWindowLongPtrW(c,GWLP_WNDPROC));SetWindowLongPtrW(c,GWLP_WNDPROC,(LONG_PTR)hoverProc);}
    placements.push_back({c,x,y,w,h,bottom,0});return c;}
static std::wstring choose(bool save,bool data=false){wchar_t path[32768]={};OPENFILENAMEW file={};file.lStructSize=sizeof(file);file.hwndOwner=window;file.lpstrFilter=L"公開憑證 (*.pem)\0*.pem\0\0";if(data)file.lpstrFilter=L"所有檔案\0*.*\0\0";file.lpstrFile=path;file.nMaxFile=32768;file.lpstrDefExt=data?nullptr:L"pem";file.Flags=OFN_NOCHANGEDIR|OFN_PATHMUSTEXIST|(save?OFN_OVERWRITEPROMPT:OFN_FILEMUSTEXIST);return (save?GetSaveFileNameW(&file):GetOpenFileNameW(&file))?path:L"";}
static bool copy(const std::wstring& s){
    if(!OpenClipboard(window))return false;
    auto bytes=(s.size()+1)*sizeof(wchar_t);
    auto mem=GlobalAlloc(GMEM_MOVEABLE,bytes);
    bool ok=false;
    if(mem){
        if(void* p=GlobalLock(mem)){
            memcpy(p,s.c_str(),bytes);GlobalUnlock(mem);
            ok=EmptyClipboard()&&SetClipboardData(CF_UNICODETEXT,mem);
        }
        if(!ok)GlobalFree(mem);
    }
    CloseClipboard();return ok;
}
// Cards fill the list's height and split its width between at most two.
static void sizePeerCards(){
    if(!out_peer)return;RECT box{};GetClientRect(out_peer,&box);
    const int count=std::max(1,std::min(2,(int)outCards.size()));
    SendMessageW(out_peer,LB_SETCOLUMNWIDTH,std::max<int>(1,box.right/count),0);
    SendMessageW(out_peer,LB_SETITEMHEIGHT,0,std::max<int>(1,box.bottom));
    InvalidateRect(out_peer,nullptr,TRUE);
}
static std::wstring chosenPeer(){
    const int at=(int)SendMessageW(out_peer,LB_GETCURSEL,0,0);
    return at>=0&&at<(int)outCards.size()?outCards[(size_t)at].first+L"（"+outCards[(size_t)at].second+L"）":L"";
}
static void rebuild_peers(int keep=-1){ // 下拉：快速檢視顯示短標籤，撤銷永遠用 peer_fps 的完整指紋
    SendMessageW(peers,CB_RESETCONTENT,0,0);int index=0,restore=0;
    for(size_t i=0;i<peer_fps.size();i++){
        const auto& fp=peer_fps[i];const auto name=i<peer_names.size()?peer_names[i]:std::string();
        std::string label=name.empty()?"裝置 "+fp.substr(0,std::min<size_t>(8,fp.size())):name+"（"+fp.substr(0,std::min<size_t>(8,fp.size()))+"）";
        SendMessageW(peers,CB_ADDSTRING,0,(LPARAM)wide(label).c_str());
        if(index==keep)restore=index;index++;
    }SendMessageW(peers,CB_SETCURSEL,restore,0);
}
static HWND sectionTitle,sectionInput,sectionFiles,manualAddress;
static HWND sectionDisplay,sectionNote,diagTitle,diagNote,sectionDiag,diag_summary,sectionAbout,about_version;
static int diagnostic=0;
static std::wstring reportText;
static ULONGLONG nextReport=0;
static bool darkUI=false,systemContrast=false;
static HBRUSH canvasBrush=nullptr,panelBrush=nullptr,sideBrush=nullptr,fieldBrush=nullptr;
static COLORREF fieldColor;
// Sidebar width and the extra room Home gives the connection diagram, in 96-dpi pixels.
static constexpr int SIDE=224,HERO_TOP=100,HERO_HEIGHT=124,HERO_SHIFT=100;
static sharescreen::Connection link;static int stageAt=0;static bool linkReceiver=false;
static std::wstring heroText();
static COLORREF canvasColor,panelColor,inkColor,mutedColor,lineColor,accentColor;
// The rest of the design language (docs/UI_GUIDELINES.md 4), set with the theme.
static COLORREF wellColor,hoverColor,accentHoverColor,accentInkColor,accentTintColor,focusColor,
    dangerColor,dangerHoverColor,stateTint;
static COLORREF rgb24(unsigned rgb){return (COLORREF)sharescreen::theme::rgb24(rgb);}
// The one dark colour set, the same as the Mac; high contrast still wins.
static const WorkspaceUI::Palette* palette=&WorkspaceUI::darkPalette;
static void applyPalette(HWND h){
    HIGHCONTRASTW contrast{};contrast.cbSize=sizeof(contrast);
    systemContrast=SystemParametersInfoW(SPI_GETHIGHCONTRAST,sizeof(contrast),&contrast,0)&&(contrast.dwFlags&HCF_HIGHCONTRASTON);
    const auto choice=sharescreen::theme::choose(systemContrast);
    palette=choice.palette;darkUI=choice.dark;
    auto color=[](unsigned value,int system){return systemContrast?GetSysColor(system):rgb24(value);};
    using namespace WorkspaceUI;
    canvasColor=color(palette->window,COLOR_WINDOW);
    panelColor=color(palette->card,COLOR_WINDOW);
    inkColor=color(palette->ink,COLOR_WINDOWTEXT);
    mutedColor=color(palette->muted,COLOR_GRAYTEXT);
    lineColor=color(palette->line,COLOR_WINDOWTEXT);
    accentColor=color(palette->accent,COLOR_HIGHLIGHT);
    wellColor=color(palette->well,COLOR_BTNFACE);hoverColor=color(palette->hover,COLOR_BTNFACE);
    accentHoverColor=color(palette->accentHover,COLOR_HIGHLIGHT);accentInkColor=color(palette->accentInk,COLOR_HIGHLIGHT);
    accentTintColor=color(palette->accentTint,COLOR_HIGHLIGHT);focusColor=color(palette->focusRing,COLOR_HIGHLIGHT);
    dangerColor=color(palette->danger,COLOR_HIGHLIGHT);dangerHoverColor=color(palette->dangerHover,COLOR_HIGHLIGHT);
    stateTint=wellColor;
    if(canvasBrush)DeleteObject(canvasBrush);
    if(panelBrush)DeleteObject(panelBrush);
    if(sideBrush)DeleteObject(sideBrush);
    if(fieldBrush)DeleteObject(fieldBrush);
    fieldColor=color(palette->well,COLOR_WINDOW);fieldBrush=CreateSolidBrush(fieldColor);
    canvasBrush=CreateSolidBrush(canvasColor);panelBrush=CreateSolidBrush(panelColor);
    sideBrush=CreateSolidBrush(color(palette->sidebar,COLOR_WINDOW));
    if(auto dll=LoadLibraryExW(L"dwmapi.dll",nullptr,LOAD_LIBRARY_SEARCH_SYSTEM32)){
        using SetAttribute=HRESULT(WINAPI*)(HWND,DWORD,LPCVOID,DWORD);
        BOOL enabled=darkUI;
        if(auto setAttr=(SetAttribute)GetProcAddress(dll,"DwmSetWindowAttribute"))setAttr(h,20,&enabled,sizeof(enabled));
        FreeLibrary(dll);
    }
    if(auto dll=LoadLibraryExW(L"uxtheme.dll",nullptr,LOAD_LIBRARY_SEARCH_SYSTEM32)){
        using Theme=HRESULT(WINAPI*)(HWND,LPCWSTR,LPCWSTR);
        if(auto theme=(Theme)GetProcAddress(dll,"SetWindowTheme"))
            for(auto& p:placements)theme(p.c,darkUI?L"DarkMode_Explorer":nullptr,nullptr);
        FreeLibrary(dll);
    }
    RedrawWindow(h,nullptr,nullptr,RDW_ERASE|RDW_INVALIDATE|RDW_ALLCHILDREN);
}
static void update_fonts(){HWND w=window;if(!w)return;HDC dc=GetDC(w);int unit=dpi?int(dpi):GetDeviceCaps(dc,LOGPIXELSY);ReleaseDC(w,dc);
    auto mk=[&](int points,int weight){return CreateFontW(-MulDiv(points,unit,72),0,0,0,weight,FALSE,FALSE,FALSE,DEFAULT_CHARSET,OUT_DEFAULT_PRECIS,CLIP_DEFAULT_PRECIS,CLEARTYPE_QUALITY,DEFAULT_PITCH,L"Microsoft JhengHei UI");};
    auto nf=mk(10,FW_NORMAL),nh=mk(10,FW_SEMIBOLD),nb=mk(30,FW_BOLD),nt=mk(15,FW_SEMIBOLD);
    if(font)DeleteObject(font);if(head)DeleteObject(head);if(big)DeleteObject(big);if(title)DeleteObject(title);
    font=nf;head=nh;big=nb;title=nt;
    for(auto&p:placements){WPARAM f=(WPARAM)font;if(p.c==pair_code_edit)f=(WPARAM)big;else if(p.c==(setup?state_label:page_title))f=(WPARAM)title;else if(p.c==pair_title||p.c==sectionTitle||p.c==sectionInput||p.c==sectionFiles||p.c==diagTitle||p.c==sectionDisplay||p.c==sectionDiag||p.c==sectionAbout)f=(WPARAM)head;SendMessageW(p.c,WM_SETFONT,f,TRUE);}
}
// Shared header and emergency controls stay available on every page.
static int page=0;
static sharescreen::RoleSwitch switching;
static std::string pending_role;
static void cancel_role(){switching.reset();pending_role.clear();}
static void change_role(const std::string& command){
    if(switching.deadline)return;
    auto status=call("{\"op\":\"status\"}");
    if(!field(status,"error").empty()){result(status);return;}
    if(!flag(status,"sharing")&&!flag(status,"out_busy")){
        result(call(command));return;
    }
    if(MessageBoxW(window,L"切換角色會停止現在的共享、鍵鼠及延伸桌面。確認繼續？",L"ShareScreen",MB_YESNO|MB_DEFBUTTON2)!=IDYES)return;
    auto reply=call("{\"op\":\"stop\"}");
    if(!field(reply,"error").empty()){result(reply);return;}
    pending_role=command;switching.begin(GetTickCount64());
    set(notice,"正在釋放目前控制，完成後自動切換。按停止可取消。");
}
static HWND check_update;
static bool workspace_live=false,receive_selected=false,session_busy=false,can_send=false;
// Standby (0.15): sharing runs with nobody connected, so paired computers can connect in.
static bool standby_on=false;
static bool pairForm=false,hasPeers=false,canTransfer=false;
static HWND roles[2],home_pair,screen_hint,detail_button,screens_empty;
// Screens before a connection: nothing to arrange yet, so say why and where to go (docs/UI_GUIDELINES.md 5).
static bool screensEmpty();
static HWND badge,heroView,displayNote;
// The header shows a line under the title only for an error, as the Mac shows its issue banner.
static bool headerAlert=false;
// Settings is one page of four cards, the same as the Mac app. Positions are 96-DPI units from
// the top of the page, before scrolling.
// Tops of the settings cards come from a flow column (manager_layout.hpp), not typed pixels.
// Cards can collapse as on the Mac (layout::settingsCollapsible): 鍵盤與滑鼠 starts open,
// 畫面與延伸桌面, 診斷 and 安裝與版本 start collapsed. The tops follow what is open.
static bool settingsOpen[layout::settingsCount]={true,true,false,true,false,false};
static int settingsTops[layout::settingsCount],settingsHeights[layout::settingsCount];
static int SET_GENERAL,SET_INPUT,SET_DISPLAY,SET_FILES,SET_DIAG,SET_ABOUT,SET_END;
static void settingsColumnNow(){
    const auto column=layout::settingsColumnFor(settingsOpen);
    for(int i=0;i<layout::settingsCount;++i){
        settingsTops[i]=column.tops[i];
        settingsHeights[i]=layout::settingsCollapsible[i]&&!settingsOpen[i]?layout::settingsCollapsedHeight:layout::settingsCardHeight[i];
    }
    SET_GENERAL=settingsTops[0];SET_INPUT=settingsTops[1];SET_DISPLAY=settingsTops[2];
    SET_FILES=settingsTops[3];SET_DIAG=settingsTops[4];SET_ABOUT=settingsTops[5];SET_END=column.end;
}
static const bool settingsColumnReady=(settingsColumnNow(),true);
static int settingsScroll=0;
static std::vector<HWND> clippedControls;
static HWND lastFocus=nullptr;
// The connection diagram moves while it waits or controls, unless Windows animations are off.
static bool heroAnimating=false;
static bool macSelected=false;
static bool manual=false;
// Sidebar tab: a left-aligned row with its shortcut, the same as the Mac sidebar.
// Three sidebar tabs since 0.15: Home (with Devices), Displays, Settings (with Diagnostics).
// Devices (page 2) and Diagnostics (page 4) stay as pages reached from Home and the details
// button; the sidebar marks the tab they belong to.
static int sidebarTab(int at){return at==2?40:at==4?43:40+at;}
static int sidebarSlot(int id){return id==43?2:id-40;}
static bool sidebarVisible(int id){return id==40||id==41||id==43;}
static Gdiplus::Color gp(COLORREF c,BYTE alpha=255){return Gdiplus::Color(alpha,GetRValue(c),GetGValue(c),GetBValue(c));}
// Phosphor-style outline glyphs, in the hand-drawn style of the hero icons: centred at (cx,cy)
// inside a box of edge `size`, stroked with rounded caps. Used by the sidebar tabs and the
// sidebar footer so the chrome carries icons like the Mac's.
// Icons are Phosphor glyphs (docs/UI_GUIDELINES.md 4), embedded as a small font that
// scripts/phosphor_subset.py cuts down to the icons workspace_ui.py lists.
static HANDLE iconFontResource=nullptr;
// Draws one icon centred on (cx, cy), size pixels tall. Draws nothing if the font did not load.
static void drawIcon(HDC dc,const wchar_t* glyph,int cx,int cy,int size,COLORREF color){
    if(!iconFontResource){
        DWORD fonts=0;
        iconFontResource=AddFontMemResourceEx((void*)sharescreen::icons::phosphorFont,sizeof(sharescreen::icons::phosphorFont),nullptr,&fonts);
        if(!iconFontResource)return;
    }
    HFONT f=CreateFontW(-size,0,0,0,FW_NORMAL,FALSE,FALSE,FALSE,DEFAULT_CHARSET,OUT_TT_ONLY_PRECIS,CLIP_DEFAULT_PRECIS,ANTIALIASED_QUALITY,DEFAULT_PITCH,L"Phosphor");
    if(!f)return;
    HGDIOBJ old=SelectObject(dc,f);SetBkMode(dc,TRANSPARENT);SetTextColor(dc,color);
    RECT r{cx-size,cy-size,cx+size,cy+size};
    DrawTextW(dc,glyph,-1,&r,DT_CENTER|DT_VCENTER|DT_SINGLELINE|DT_NOPREFIX);
    SelectObject(dc,old);DeleteObject(f);
}
static bool inHomeCard(HWND c);
// The well and border a text box draws in: its slot. The box itself sits inside it, so the
// text has room and a one-line box is vertically centred (2026-12-31 Windows run).
static std::vector<std::pair<HWND,RECT>> fieldFrames;
static bool isSwitch(int id){return id==4||id==98||(id>=50&&id<=52);}
static void drawSwitch(const NMCUSTOMDRAW& draw){
    HWND c=draw.hdr.hwndFrom;HDC dc=draw.hdc;RECT r=draw.rc;
    const bool on=SendMessageW(c,BM_GETCHECK,0,0)==BST_CHECKED,enabled=IsWindowEnabled(c);
    const bool hot=enabled&&(draw.uItemState&CDIS_HOT),focused=draw.uItemState&CDIS_FOCUS;
    FillRect(dc,&r,panelBrush);
    SetBkMode(dc,TRANSPARENT);auto oldFont=SelectObject(dc,(HFONT)SendMessageW(c,WM_GETFONT,0,0));
    SetTextColor(dc,enabled?inkColor:mutedColor);
    auto label=text(c);RECT textBox=r;SIZE size{};
    GetTextExtentPoint32W(dc,label.c_str(),int(label.size()),&size);
    DrawTextW(dc,label.c_str(),-1,&textBox,DT_LEFT|DT_VCENTER|DT_SINGLELINE|DT_NOPREFIX);
    SelectObject(dc,oldFont);
    const int w=S(36),h=S(20),x=std::min<int>(r.left+size.cx+S(10),r.right-w-S(3)),y=(r.top+r.bottom-h)/2;
    Gdiplus::Graphics g(dc);g.SetSmoothingMode(Gdiplus::SmoothingModeAntiAlias);
    const COLORREF track=!enabled?wellColor:on?(hot?accentHoverColor:accentColor):lineColor;
    const COLORREF edge=!enabled?lineColor:on?track:(hot?accentInkColor:lineColor);
    Gdiplus::GraphicsPath path;const float d=float(h);
    path.AddArc(float(x),float(y),d,d,90,180);path.AddArc(float(x+w-h),float(y),d,d,270,180);path.CloseFigure();
    Gdiplus::SolidBrush fill(gp(track));g.FillPath(&fill,&path);
    Gdiplus::Pen pen(gp(edge),float(S(1)));g.DrawPath(&pen,&path);
    const float knob=float(h-S(4)),kx=float(on?x+w-h+S(2):x+S(2));
    Gdiplus::SolidBrush ball(gp(enabled?(on?RGB(255,255,255):inkColor):mutedColor));g.FillEllipse(&ball,kx,float(y+S(2)),knob,knob);
    if(focused){
        Gdiplus::GraphicsPath ring;const float e=float(S(2)),rd=d+2*e;
        ring.AddArc(x-e,y-e,rd,rd,90,180);ring.AddArc(x+w-h-e,y-e,rd,rd,270,180);ring.CloseFigure();
        Gdiplus::Pen focus(gp(focusColor),float(S(2)));g.DrawPath(&focus,&ring);
    }
}
// Subclass a control without comctl32 (the agent imports no comctl32, see build.rs): the
// previous window procedure is kept in a property and called through.
static LRESULT callOld(HWND h,UINT m,WPARAM w,LPARAM l){
    return CallWindowProcW((WNDPROC)GetPropW(h,L"ShareScreenOldProc"),h,m,w,l);
}
static void subclass(HWND c,WNDPROC proc){
    if(!c)return;
    SetPropW(c,L"ShareScreenOldProc",(HANDLE)GetWindowLongPtrW(c,GWLP_WNDPROC));
    SetWindowLongPtrW(c,GWLP_WNDPROC,(LONG_PTR)proc);
}
static bool isEdit(HWND c){wchar_t cls[8]{};return c&&GetClassNameW(c,cls,8)&&!lstrcmpiW(cls,L"Edit");}
// The six-digit code box shows its digits in 3 + 3 slots, the same as the Mac. It stays a
// normal edit box, so typing, paste and screen readers see one field with the digits.
// The address box's hint, in the muted text colour: the system cue banner draws it in a fixed
// grey that is too faint on the dark field (2026-12-31 Windows run, #575757, about 1.9:1).
static LRESULT CALLBACK cueProc(HWND h,UINT m,WPARAM w,LPARAM l){
    // Shown until something is typed, focused or not, like the Mac's placeholder. The caret is
    // hidden between BeginPaint and EndPaint, so it still shows over the hint.
    if(m==WM_PAINT&&GetWindowTextLengthW(h)==0){
        PAINTSTRUCT ps{};HDC dc=BeginPaint(h,&ps);RECT r;GetClientRect(h,&r);
        FillRect(dc,&r,fieldBrush?fieldBrush:panelBrush);
        RECT text{};SendMessageW(h,EM_GETRECT,0,(LPARAM)&text);
        SetBkMode(dc,TRANSPARENT);SetTextColor(dc,mutedColor);SelectObject(dc,(HFONT)SendMessageW(h,WM_GETFONT,0,0));
        DrawTextW(dc,L"已配對可留空，自動偵測",-1,&text,DT_LEFT|DT_VCENTER|DT_SINGLELINE|DT_NOPREFIX|DT_END_ELLIPSIS);
        EndPaint(h,&ps);return 0;
    }
    if(m==WM_NCDESTROY){LRESULT r=callOld(h,m,w,l);RemovePropW(h,L"ShareScreenOldProc");return r;}
    LRESULT r=callOld(h,m,w,l);
    // Typing into an empty box draws only the new character: repaint so the hint goes away.
    switch(m){
    case WM_SETFOCUS:case WM_KILLFOCUS:case WM_SETTEXT:case WM_CHAR:case WM_KEYDOWN:
    case WM_PASTE:case WM_CUT:case WM_CLEAR:case WM_UNDO:case EM_REPLACESEL:
        InvalidateRect(h,nullptr,TRUE);break;
    }
    return r;
}
static LRESULT CALLBACK codeSlotsProc(HWND h,UINT m,WPARAM w,LPARAM l){
    if(m==WM_ERASEBKGND)return 1;
    if(m==WM_PAINT){
        PAINTSTRUCT ps{};HDC dc=BeginPaint(h,&ps);RECT r;GetClientRect(h,&r);
        FillRect(dc,&r,panelBrush);
        const std::wstring code=[&]{wchar_t b[8]{};GetWindowTextW(h,b,8);return std::wstring(b);}();
        const bool focused=GetFocus()==h;
        const int gap=S(6),split=S(10),slot=(int(r.right)-5*gap-split)/6,height=int(r.bottom);
        Gdiplus::Graphics g(dc);g.SetSmoothingMode(Gdiplus::SmoothingModeAntiAlias);
        SetBkMode(dc,TRANSPARENT);SelectObject(dc,title);
        for(int i=0;i<6;++i){
            const int x=i*(slot+gap)+(i>=3?split:0);
            const bool filled=i<int(code.size()),active=focused&&i==int(code.size());
            const COLORREF fill=filled?accentTintColor:wellColor;
            Gdiplus::GraphicsPath path;const float d=float(S(WorkspaceUI::radiusControl*2));
            Gdiplus::RectF b(float(x)+1,1,float(slot)-2,float(height)-2);
            path.AddArc(b.X,b.Y,d,d,180,90);path.AddArc(b.X+b.Width-d,b.Y,d,d,270,90);
            path.AddArc(b.X+b.Width-d,b.Y+b.Height-d,d,d,0,90);path.AddArc(b.X,b.Y+b.Height-d,d,d,90,90);path.CloseFigure();
            Gdiplus::SolidBrush brush(gp(fill));g.FillPath(&brush,&path);
            Gdiplus::Pen pen(gp(filled||active?accentColor:lineColor),float(active?S(2):S(1)));g.DrawPath(&pen,&path);
            if(filled){
                RECT cell{x,0,x+slot,height};SetTextColor(dc,inkColor);
                DrawTextW(dc,code.substr(i,1).c_str(),1,&cell,DT_CENTER|DT_VCENTER|DT_SINGLELINE|DT_NOPREFIX);
            }
        }
        EndPaint(h,&ps);return 0;
    }
    if(m==WM_NCDESTROY){LRESULT r=callOld(h,m,w,l);RemovePropW(h,L"ShareScreenOldProc");return r;}
    LRESULT result=callOld(h,m,w,l);
    // The box draws typed text and selections straight away, outside WM_PAINT: paint the
    // slots again over it, and keep the caret hidden since the active slot shows where it is.
    switch(m){
    case WM_CHAR:case WM_KEYDOWN:case WM_PASTE:case WM_CUT:case WM_CLEAR:case WM_UNDO:case WM_SETTEXT:
    case EM_REPLACESEL:case WM_LBUTTONDOWN:case WM_LBUTTONUP:case WM_MOUSEMOVE:case WM_SETFOCUS:case WM_KILLFOCUS:
        if(m==WM_SETFOCUS)HideCaret(h);
        InvalidateRect(h,nullptr,FALSE);UpdateWindow(h);break;
    }
    return result;
}
// The 2 px keyboard focus outline in focusRing, inside the control so it is never clipped.
static void drawFocusRing(HDC dc,RECT r,int radius,bool high){
 if(high){InflateRect(&r,-S(3),-S(3));DrawFocusRect(dc,&r);return;}
 auto pen=CreatePen(PS_INSIDEFRAME,S(2),focusColor);
 auto oldPen=SelectObject(dc,pen);auto oldBrush=SelectObject(dc,GetStockObject(NULL_BRUSH));
 RoundRect(dc,r.left,r.top,r.right,r.bottom,radius,radius);
 SelectObject(dc,oldPen);SelectObject(dc,oldBrush);DeleteObject(pen);
}
static void drawSidebarTab(const DRAWITEMSTRUCT& item){
 auto dc=item.hDC;RECT rect=item.rcItem;int saved=SaveDC(dc);
 const bool selected=sidebarTab(page)==int(item.CtlID);
 FillRect(dc,&rect,sideBrush);
 // Selected: accentTint with a 1.5 px accent border; under the pointer: the hover colour.
 const bool hot=!selected&&(hotButton==item.hwndItem||(item.itemState&ODS_SELECTED));
 if(selected||hot){
   auto tint=CreateSolidBrush(systemContrast?accentColor:selected?accentTintColor:hoverColor);
   auto pen=selected&&!systemContrast?CreatePen(PS_INSIDEFRAME,std::max(2,S(3)/2),accentColor):nullptr;
   SelectObject(dc,tint);SelectObject(dc,pen?(HGDIOBJ)pen:GetStockObject(NULL_PEN));
   RoundRect(dc,rect.left,rect.top,rect.right+1,rect.bottom+1,S(WorkspaceUI::radiusControl*2),S(WorkspaceUI::radiusControl*2));
   RestoreDC(dc,saved);saved=SaveDC(dc);DeleteObject(tint);if(pen)DeleteObject(pen);
 }
 SetBkMode(dc,TRANSPARENT);SelectObject(dc,font);
 const COLORREF tabInk=systemContrast&&selected?GetSysColor(COLOR_HIGHLIGHTTEXT):selected?rgb24(palette->accentInk):inkColor;
 RECT label=rect;label.left+=S(12);label.right-=S(12);
 // The same icons as the Mac sidebar: house, monitor, sliders.
 drawIcon(dc,int(item.CtlID)==41?WorkspaceUI::iconDisplays:int(item.CtlID)==43?WorkspaceUI::iconSettings:WorkspaceUI::iconHome,
          label.left+S(9),(rect.top+rect.bottom)/2,S(18),tabInk);
 SelectObject(dc,font);
 label.left+=S(26);
 SetTextColor(dc,tabInk);
 auto title=text(item.hwndItem);
 DrawTextW(dc,title.c_str(),-1,&label,DT_LEFT|DT_VCENTER|DT_SINGLELINE|DT_NOPREFIX);
 SetTextColor(dc,mutedColor);
 auto key=L"Ctrl＋"+std::to_wstring(sidebarSlot(int(item.CtlID))+1);
 DrawTextW(dc,key.c_str(),-1,&label,DT_RIGHT|DT_VCENTER|DT_SINGLELINE|DT_NOPREFIX);
 if(item.itemState&ODS_FOCUS)drawFocusRing(dc,item.rcItem,S(WorkspaceUI::radiusControl*2),systemContrast);
 RestoreDC(dc,saved);
}
// One paired device on Home: a card with the name and the fingerprint start; the chosen one is tinted.
static void drawPeerCard(const DRAWITEMSTRUCT& item){
 if(item.itemID==(UINT)-1||item.itemID>=outCards.size())return;
 auto dc=item.hDC;RECT rect=item.rcItem;int saved=SaveDC(dc);
 FillRect(dc,&rect,panelBrush?panelBrush:GetSysColorBrush(COLOR_WINDOW));
 const bool selected=item.itemState&ODS_SELECTED, disabled=item.itemState&ODS_DISABLED;
 RECT card=rect;card.right-=S(4);
 auto fill=CreateSolidBrush(selected?(systemContrast?accentColor:rgb24(palette->accentTint)):canvasColor);
 auto edge=CreatePen(PS_SOLID,1,selected?accentColor:lineColor);
 SelectObject(dc,fill);SelectObject(dc,edge);
 RoundRect(dc,card.left,card.top,card.right,card.bottom,S(WorkspaceUI::radiusControl*2),S(WorkspaceUI::radiusControl*2));
 RestoreDC(dc,saved);saved=SaveDC(dc);DeleteObject(fill);DeleteObject(edge);
 SetBkMode(dc,TRANSPARENT);SelectObject(dc,font);
 const auto& [name,id]=outCards[item.itemID];
 RECT line=card;line.left+=S(12);line.right-=S(12);
 SetTextColor(dc,systemContrast&&selected?GetSysColor(COLOR_HIGHLIGHTTEXT):disabled?mutedColor:selected?rgb24(palette->accentInk):inkColor);
 DrawTextW(dc,name.c_str(),-1,&line,DT_LEFT|DT_VCENTER|DT_SINGLELINE|DT_NOPREFIX|DT_END_ELLIPSIS);
 SetTextColor(dc,mutedColor);
 DrawTextW(dc,(selected?L"已選取  "+id:id).c_str(),-1,&line,DT_RIGHT|DT_VCENTER|DT_SINGLELINE|DT_NOPREFIX);
 if(item.itemState&ODS_FOCUS){RECT focus=card;InflateRect(&focus,-S(3),-S(3));DrawFocusRect(dc,&focus);}
 RestoreDC(dc,saved);
}
// "控制其他電腦 | 接受控制": one segment of the switch at the top of Home, as on the Mac.
static void drawRoleSegment(const DRAWITEMSTRUCT& item){
 auto dc=item.hDC;RECT rect=item.rcItem;int saved=SaveDC(dc);
 const bool selected=receive_selected==(item.CtlID==46);
 const bool disabled=item.itemState&ODS_DISABLED;
 auto well=CreateSolidBrush(systemContrast?canvasColor:rgb24(palette->well));
 FillRect(dc,&rect,well);DeleteObject(well);
 const bool hot=!selected&&!disabled&&(hotButton==item.hwndItem||(item.itemState&ODS_SELECTED));
 if(selected||hot){
   // The same selected look as the sidebar: accentTint, a 1.5 px accent border, accentInk.
   auto fill=CreateSolidBrush(systemContrast?accentColor:selected?accentTintColor:hoverColor);
   auto pen=selected&&!systemContrast?CreatePen(PS_INSIDEFRAME,std::max(2,S(3)/2),accentColor):nullptr;
   SelectObject(dc,fill);SelectObject(dc,pen?(HGDIOBJ)pen:GetStockObject(NULL_PEN));
   RoundRect(dc,rect.left,rect.top,rect.right+1,rect.bottom+1,S(WorkspaceUI::radiusControl*2),S(WorkspaceUI::radiusControl*2));
   RestoreDC(dc,saved);saved=SaveDC(dc);DeleteObject(fill);if(pen)DeleteObject(pen);
 }
 SetBkMode(dc,TRANSPARENT);SelectObject(dc,font);
 SetTextColor(dc,selected?(systemContrast?GetSysColor(COLOR_HIGHLIGHTTEXT):accentInkColor):disabled?mutedColor:inkColor);
 auto label=text(item.hwndItem);
 DrawTextW(dc,label.c_str(),-1,&rect,DT_CENTER|DT_VCENTER|DT_SINGLELINE|DT_NOPREFIX);
 if(item.itemState&ODS_FOCUS)drawFocusRing(dc,item.rcItem,S(WorkspaceUI::radiusControl*2),systemContrast);
 RestoreDC(dc,saved);
}
// The right part of a collapsible settings card's title row: a short summary while collapsed
// and the chevron, the same as the Mac's SettingsExpanderCard.
// Shown open or collapsed, as on the Mac. 畫面與延伸桌面 has none: the Windows card only points
// to the Screens page, while the Mac's shows the quality it sends.
static std::wstring settingsSummary(int section){
    if(section==layout::settingsDiag)return text(badge);
    if(section==layout::settingsAbout)return text(about_version);
    if(section==layout::settingsInput)return L"游標 "+text(GetDlgItem(window,84))+L"，捲動 "+text(GetDlgItem(window,85));
    return L"";
}
static void drawSettingsToggle(const DRAWITEMSTRUCT& item){
 const int section=int(item.CtlID)-150;
 auto dc=item.hDC;RECT r=item.rcItem;const int saved=SaveDC(dc);
 const bool hot=hotButton==item.hwndItem||(item.itemState&ODS_SELECTED);
 FillRect(dc,&r,panelBrush);SetBkMode(dc,TRANSPARENT);
 // The icon and title the card's static title shows when the card cannot collapse.
 const HWND titles[]={sectionTitle,sectionInput,sectionDisplay,sectionFiles,sectionDiag,sectionAbout};
 const wchar_t* glyphs[]={WorkspaceUI::iconGeneral,WorkspaceUI::iconInput,WorkspaceUI::iconDisplay,WorkspaceUI::iconFiles,WorkspaceUI::iconDiagnostics,WorkspaceUI::iconAbout};
 {
  const int cx=r.left+S(16),cy=(r.top+r.bottom)/2,half=S(13);
  auto tint=CreateSolidBrush(systemContrast?canvasColor:rgb24(palette->accentTint));
  SelectObject(dc,tint);SelectObject(dc,GetStockObject(NULL_PEN));
  RoundRect(dc,cx-half,cy-half,cx+half+1,cy+half+1,S(WorkspaceUI::radiusControl),S(WorkspaceUI::radiusControl));
  DeleteObject(tint);
  drawIcon(dc,glyphs[section],cx,cy,S(16),systemContrast?inkColor:rgb24(palette->accentInk));
  RECT name=r;name.left+=S(36);name.right-=S(240);
  SelectObject(dc,head);SetTextColor(dc,inkColor);
  const auto label=text(titles[section]);
  DrawTextW(dc,label.c_str(),-1,&name,DT_LEFT|DT_VCENTER|DT_SINGLELINE|DT_NOPREFIX|DT_END_ELLIPSIS);
 }
 SelectObject(dc,font);
 RECT label=r;label.left=r.right-S(240);label.right-=S(30);
 SetTextColor(dc,hot?inkColor:mutedColor);
 auto summary=settingsSummary(section);
 DrawTextW(dc,summary.c_str(),-1,&label,DT_RIGHT|DT_VCENTER|DT_SINGLELINE|DT_NOPREFIX|DT_END_ELLIPSIS);
 drawIcon(dc,settingsOpen[section]?WorkspaceUI::iconExpanded:WorkspaceUI::iconCollapsed,r.right-S(14),(r.top+r.bottom)/2,S(14),hot?inkColor:mutedColor);
 if(item.itemState&ODS_FOCUS)drawFocusRing(dc,r,S(WorkspaceUI::radiusControl*2),systemContrast);
 RestoreDC(dc,saved);
}
static bool drawWorkspaceButton(const DRAWITEMSTRUCT& item){
 const auto id=item.CtlID;
 if(id>=40&&id<=44){drawSidebarTab(item);return true;}
 if(id==45||id==46){drawRoleSegment(item);return true;}
 if(id>=150&&id<150+layout::settingsCount){drawSettingsToggle(item);return true;}
 bool mode=id==34||id==35;
 bool primary=id==1||id==27||id==38;
 bool pill=id==54;
 bool category=id>=60&&id<=66;
 bool secondary=!category&&!pill&&!mode&&!primary&&(id<40||id>46);
 if(secondary&&item.CtlType!=ODT_BUTTON)return false;
 bool role=id==45||id==46, selected=role?(receive_selected==(id==46)):(page==int(id)-40);
 if(category)selected=int(id)==64+diagnostic;
 if(pill)selected=true;
 if(mode)selected=workspace_live&&(macSelected==(id==35));
 if(primary)selected=!(item.itemState&ODS_DISABLED);
 auto dc=item.hDC;auto rect=item.rcItem;
 int saved=SaveDC(dc);
 HIGHCONTRASTW contrast{};contrast.cbSize=sizeof(contrast);
 const bool high=SystemParametersInfoW(SPI_GETHIGHCONTRAST,sizeof(contrast),&contrast,0)&&(contrast.dwFlags&HCF_HIGHCONTRASTON);
 const bool disabled=item.itemState&ODS_DISABLED,pressed=item.itemState&ODS_SELECTED;
 const bool lit=!disabled&&(pressed||hotButton==item.hwndItem);
 const bool stop=id==2;
 // The buttons of docs/UI_GUIDELINES.md 4: primary is accent with white text, stop is danger
 // with white text, secondary is the well with a line border, a selected choice is accentTint
 // with an accent border, the header status is its tone on its tint. Disabled buttons are the
 // well with muted text. High contrast keeps the system colours.
 const auto bg=(secondary&&!stop&&((page==3&&id!=11&&id!=48)||(page==4&&(id==67||id==68))||inHomeCard(item.hwndItem)))?panelColor:canvasColor;
 COLORREF fill,border,ink;int borderWidth=S(1);
 if(high){
   const bool solid=selected&&!(role||mode||pill);
   fill=solid||(stop&&!disabled)?accentColor:pressed?lineColor:bg;border=selected?accentColor:lineColor;
   ink=disabled&&!selected?mutedColor:(solid||(stop&&!disabled))?GetSysColor(COLOR_HIGHLIGHTTEXT):inkColor;
 }else if(pill){fill=stateTint;border=stateTint;ink=state_colour;}
 else if(disabled&&!(role||mode)){fill=wellColor;border=wellColor;ink=mutedColor;}
 else if(stop){fill=lit?dangerHoverColor:dangerColor;border=fill;ink=RGB(255,255,255);}
 else if(primary){fill=lit?accentHoverColor:accentColor;border=fill;ink=RGB(255,255,255);}
 else if(selected){fill=accentTintColor;border=accentColor;ink=accentInkColor;borderWidth=std::max(2,S(3)/2);}
 else{fill=lit?hoverColor:wellColor;border=lit?accentInkColor:lineColor;ink=disabled?mutedColor:inkColor;}
 FillRect(dc,&rect,bg==panelColor?panelBrush:canvasBrush);
 auto brush=CreateSolidBrush(fill);
 auto pen=CreatePen(PS_INSIDEFRAME,borderWidth,border);
 SelectObject(dc,brush);SelectObject(dc,pen);
 const int radius=pill?rect.bottom:S(role||mode?24:16);
 RoundRect(dc,0,0,rect.right,rect.bottom,radius,radius);
 SetBkMode(dc,TRANSPARENT);
 SetTextColor(dc,ink);
 SelectObject(dc,(role||(mode&&selected))?head:font);
 auto label=text(item.hwndItem);
 if(role||mode){
   InflateRect(&rect,-S(16),-S(9));
   DrawTextW(dc,label.c_str(),-1,&rect,DT_LEFT|DT_SINGLELINE|DT_NOPREFIX);
   if(role)DrawTextW(dc,selected?L"◉":L"○",-1,&rect,DT_RIGHT|DT_SINGLELINE);
   SelectObject(dc,font);
   rect.top+=S(25);
   SetTextColor(dc,selected&&!high?accentInkColor:disabled?mutedColor:inkColor);
   DrawTextW(dc,mode?(id==34?WorkspaceUI::windowsHint:WorkspaceUI::macHint):id==45?WorkspaceUI::controllerHint:WorkspaceUI::receiverHint,-1,&rect,DT_LEFT|DT_SINGLELINE|DT_END_ELLIPSIS);
 }else DrawTextW(dc,label.c_str(),-1,&rect,DT_CENTER|DT_VCENTER|DT_SINGLELINE|DT_NOPREFIX);
 if(item.itemState&ODS_FOCUS)drawFocusRing(dc,item.rcItem,radius,high);
 RestoreDC(dc,saved);DeleteObject(brush);DeleteObject(pen);return true;
}
static HWND pages[5],clipboard_note,transfer_state,screen_info,home_help,settings_help;
// Screen readers: owner-drawn tabs and cards are plain push buttons to Windows, so annotate
// their real role and whether they are selected, as the Mac app does with isSelected.
static IAccPropServices* accProps=nullptr;
static unsigned long long accSignature=~0ull;
static void accName(HWND c,const wchar_t* name){if(accProps&&c)accProps->SetHwndPropStr(c,OBJID_CLIENT,CHILDID_SELF,PROPID_ACC_NAME,name);}
static void accRole(HWND c,long role,bool selected){
    if(!accProps||!c)return;
    VARIANT v;VariantInit(&v);v.vt=VT_I4;
    v.lVal=role;accProps->SetHwndProp(c,OBJID_CLIENT,CHILDID_SELF,PROPID_ACC_ROLE,v);
    const long pick=role==ROLE_SYSTEM_PAGETAB?STATE_SYSTEM_SELECTABLE|(selected?STATE_SYSTEM_SELECTED:0):(selected?STATE_SYSTEM_CHECKED:0);
    v.lVal=pick|(IsWindowEnabled(c)?STATE_SYSTEM_FOCUSABLE:STATE_SYSTEM_UNAVAILABLE)|(IsWindowVisible(c)?0:STATE_SYSTEM_INVISIBLE);
    accProps->SetHwndProp(c,OBJID_CLIENT,CHILDID_SELF,PROPID_ACC_STATE,v);
}
static bool settingsSlot(HWND c,int& x,int& y,int& w,int& h);
// Tab goes down the settings page in reading order (2026-12-31 Windows run: it went to
// 檢查更新 first), so chain the settings controls by their slot, top to bottom.
static void settingsTabOrder(){
    std::vector<std::pair<std::pair<int,int>,HWND>> order;
    for(auto& p:placements){int x=0,y=0,w=-1,h=0;if(settingsSlot(p.c,x,y,w,h))order.push_back({{y,x},p.c});}
    std::stable_sort(order.begin(),order.end(),[](auto& a,auto& b){return a.first<b.first;});
    HWND after=GetDlgItem(window,44);
    for(auto& o:order){SetWindowPos(o.second,after,0,0,0,0,SWP_NOMOVE|SWP_NOSIZE|SWP_NOACTIVATE);after=o.second;}
}
// A read-only multi-line box asks for Tab and then does nothing with it, so focus could not
// leave the diagnostics box (2026-12-31 Windows run). Let Tab move on.
static LRESULT CALLBACK passTabProc(HWND h,UINT m,WPARAM w,LPARAM l){
    LRESULT r=callOld(h,m,w,l);
    if(m==WM_NCDESTROY)RemovePropW(h,L"ShareScreenOldProc");
    if(m==WM_GETDLGCODE)r&=~(DLGC_WANTTAB|DLGC_WANTALLKEYS);
    return r;
}
// A card toggle reads as its card's title and whether the card is open, like the Mac's.
static void accSettingsToggles(){
    if(!accProps)return;
    const HWND titles[]={sectionTitle,sectionInput,sectionDisplay,sectionFiles,sectionDiag,sectionAbout};
    for(int i=0;i<layout::settingsCount;++i){
        HWND c=GetDlgItem(window,150+i);if(!c)continue;
        // The Win32 button has no UIA ExpandCollapse pattern; say the state in the name too.
        // It stays a push button: as an outline button UIA showed a Pane with no Invoke
        // (2026-12-31 Windows run of c9e254c).
        accName(c,(text(titles[i])+(settingsOpen[i]?L"，已展開":L"，已收合")).c_str());
        VARIANT v;VariantInit(&v);v.vt=VT_I4;
        v.lVal=ROLE_SYSTEM_PUSHBUTTON;accProps->SetHwndProp(c,OBJID_CLIENT,CHILDID_SELF,PROPID_ACC_ROLE,v);
        v.lVal=(settingsOpen[i]?STATE_SYSTEM_EXPANDED:STATE_SYSTEM_COLLAPSED)|STATE_SYSTEM_FOCUSABLE|(IsWindowVisible(c)?0:STATE_SYSTEM_INVISIBLE);
        accProps->SetHwndProp(c,OBJID_CLIENT,CHILDID_SELF,PROPID_ACC_STATE,v);
    }
}
static void updateAccessibility(){
    accSettingsToggles();
    if(!accProps)return;
    unsigned long long sig=page|diagnostic<<6|(unsigned long long)receive_selected<<9|(unsigned long long)workspace_live<<10|(unsigned long long)macSelected<<11;
    int bit=12;
    for(HWND c:{roles[0],roles[1],GetDlgItem(window,34),GetDlgItem(window,35)}){
        sig|=(unsigned long long)(IsWindowEnabled(c)?1:0)<<bit;
        sig|=(unsigned long long)(IsWindowVisible(c)?1:0)<<(bit+1);
        bit+=2;
    }
    if(sig==accSignature)return;
    accSignature=sig;
    for(int i=0;i<5;i++)accRole(pages[i],ROLE_SYSTEM_PAGETAB,sidebarTab(page)==40+i);
    for(int id=64;id<=66;id++)accRole(GetDlgItem(window,id),ROLE_SYSTEM_PAGETAB,id-64==diagnostic);
    accRole(roles[0],ROLE_SYSTEM_RADIOBUTTON,!receive_selected);
    accRole(roles[1],ROLE_SYSTEM_RADIOBUTTON,receive_selected);
    accRole(GetDlgItem(window,34),ROLE_SYSTEM_RADIOBUTTON,workspace_live&&!macSelected);
    accRole(GetDlgItem(window,35),ROLE_SYSTEM_RADIOBUTTON,workspace_live&&macSelected);
}
static void accSetup(){
    if(!accProps&&FAILED(CoCreateInstance(CLSID_AccPropServices,nullptr,CLSCTX_INPROC_SERVER,IID_IAccPropServices,(void**)&accProps)))accProps=nullptr;
    accSignature=~0ull;
    accName(screen_info,L"螢幕與連線資訊");accName(diag_edit,L"診斷內容");accName(pair_code_edit,L"本機配對碼");accName(diag_summary,L"診斷摘要");
    accName(out_ip,WorkspaceUI::peerAddress);accName(out_code,WorkspaceUI::sixDigitCode);accName(out_peer,WorkspaceUI::pairedDevices);
    accName(peers,L"已配對的裝置");
    // Sliders take the nearest earlier label as their name, which is the value (1.0×), not the
    // setting; name them, and say which setting the speed presets change.
    accName(GetDlgItem(window,80),WorkspaceUI::pointer);accName(GetDlgItem(window,81),WorkspaceUI::scroll);
    accName(GetDlgItem(window,76),L"速度：慢");accName(GetDlgItem(window,77),L"速度：標準");accName(GetDlgItem(window,78),L"速度：快");
    accName(GetDlgItem(window,34),WorkspaceUI::windowsMode);accName(GetDlgItem(window,35),WorkspaceUI::macMode);
}
static bool contains(const std::vector<HWND>& group, HWND c){
    return std::find(group.begin(),group.end(),c)!=group.end();
}
static bool visibleBit(HWND c){return c&&(GetWindowLongPtrW(c,GWL_STYLE)&WS_VISIBLE)!=0;}
// Where a control sits on the settings page: 96-DPI units, unscrolled. x and w stay -1 to keep them.
// Which settings card a control sits in, -1 for none. Titles count as their card.
static int settingsSectionOf(HWND c){
    if(!c)return -1;
    const int id=GetDlgCtrlID(c);
    if(c==sectionTitle||c==startup||c==status_hud||c==sectionNote)return layout::settingsGeneral;
    if(c==sectionInput||(id>=76&&id<=86)||(id>=50&&id<=52)||c==settings_help)return layout::settingsInput;
    if(c==sectionDisplay||c==displayNote)return layout::settingsDisplay;
    if(c==sectionFiles||c==clipboard_note||c==transfer_state||(id>=30&&id<=32))return layout::settingsFiles;
    if(c==sectionDiag||c==diag_summary||id==55)return layout::settingsDiag;
    if(c==sectionAbout||c==about_version||c==check_update)return layout::settingsAbout;
    if(id>=150&&id<150+layout::settingsCount)return id-150;
    return -1;
}
// The control stays on screen when its card is collapsed: the card's title and its toggle.
static bool settingsHeader(HWND c){
    const int id=GetDlgCtrlID(c);
    return c==sectionTitle||c==sectionInput||c==sectionDisplay||c==sectionFiles||c==sectionDiag||c==sectionAbout||(id>=150&&id<150+layout::settingsCount);
}
static bool settingsCollapsedMember(HWND c){
    const int s=settingsSectionOf(c);
    return s>=0&&layout::settingsCollapsible[s]&&!settingsOpen[s]&&!settingsHeader(c);
}
static bool settingsSlot(HWND c,int& x,int& y,int& w,int& h){
    if(!c)return false;
    const int id=GetDlgCtrlID(c);
    auto at=[&](int top,int nx,int nw,int nh){y=top;if(nx>=0)x=nx;if(nw>=0)w=nw;if(nh>=0)h=nh;return true;};
    if(c==sectionTitle)return at(SET_GENERAL+17,72,650,24);
    if(c==startup)return at(SET_GENERAL+92,36,460,26);
    if(c==check_update)return at(SET_ABOUT+50,540,175,34);
    if(c==status_hud)return at(SET_GENERAL+56,36,460,26);
    if(c==sectionNote)return at(SET_GENERAL+122,36,680,24);
    if(c==sectionInput)return at(SET_INPUT+17,72,300,24);
    if(id>=76&&id<=79)return at(SET_INPUT+47,-1,-1,29);
    if(id==86)return at(SET_INPUT+51,-1,-1,24);
    if(id==82||id==84)return at(SET_INPUT+84,-1,-1,23);
    if(id==83||id==85)return at(SET_INPUT+149,-1,-1,23);
    if(id==80||id==81)return at(SET_INPUT+(id==80?108:173),-1,-1,34);
    if(id>=50&&id<=52)return at(SET_INPUT+(id==51?218:id==50?251:284),36,680,30);
    if(c==settings_help)return at(SET_INPUT+317,36,680,42);
    if(c==sectionDisplay)return at(SET_DISPLAY+17,72,300,24);
    if(c==displayNote)return at(SET_DISPLAY+50,36,680,44);
    if(c==sectionFiles)return at(SET_FILES+17,72,650,24);
    if(c==clipboard_note)return at(SET_FILES+52,36,680,26);
    if(c==transfer_state)return at(SET_FILES+88,36,680,42);
    if(id>=30&&id<=32)return at(SET_FILES+140,id==30?36:id==31?200:364,150,32);
    if(c==sectionDiag)return at(SET_DIAG+17,72,300,24);
    if(c==diag_summary)return at(SET_DIAG+50,36,680,92);
    if(id==55)return at(SET_DIAG+150,36,230,32);
    if(c==sectionAbout)return at(SET_ABOUT+17,72,300,24);
    // A collapsible card's whole title row: icon, title, summary and chevron, as on the Mac.
    if(id>=150&&id<150+layout::settingsCount)return at(settingsTops[id-150]+9,36,684,40);
    if(c==about_version)return at(SET_ABOUT+52,36,460,24);
    return false;
}
static bool isSetting(HWND c){int x=-1,y=0,w=-1,h=0;return settingsSlot(c,x,y,w,h);}
// The part of the window the settings cards scroll in, in pixels: below the page header and
// above the footer text and buttons.
// The footer hint shares the button row while 另存檔案 and 略過 are hidden, which is almost
// always; they only appear for a file from an older Mac.
static bool footerInline(){return !visibleBit(GetDlgItem(window,31));}
// Home: the diagram has a fixed height; the card under it starts right below it.
static int heroShift(){return workspace_live?HERO_SHIFT:14;}
static int homeCardTop(){return (workspace_live?140:226)+heroShift();}
// With a typed address the status line sits where 顯示配對碼 is (2026-12-31 Windows run of
// b39562c: the two overlapped). Its default text repeats the address box's hint, so it only
// shows for a real message, and then 顯示配對碼 and the card move down a row.
static bool outMessage=false;
static bool manualInfoRow(){return manual&&!pairForm&&outMessage;}
static int homeCardBottom(){return (workspace_live?461:(pairForm?506:460+(manualInfoRow()?52:0)))+heroShift();}
static bool inHomeCard(HWND c){
    if(page!=0||!c)return false;
    RECT box;GetWindowRect(c,&box);MapWindowPoints(nullptr,window,(POINT*)&box,2);
    return box.top>=S(homeCardTop())&&box.bottom<=S(homeCardBottom());
}
static void settingsView(const RECT& r,int& top,int& bottom){
    top=S(100);bottom=int(r.bottom)-S(8);
    for(auto& p:placements){
        if(!p.bottom||!visibleBit(p.c)||isSetting(p.c))continue;
        if(p.c==notice&&text(notice).empty())continue;
        if(p.c==hint_label&&footerInline())continue;
        bottom=std::min(bottom,int(r.bottom)-S(p.bottom+p.h)-S(8));
    }
}
static int settingsMax(){
    RECT r{};if(!GetClientRect(window,&r))return 0;
    int top,bottom;settingsView(r,top,bottom);
    return std::max(0,int(SET_END)-MulDiv(bottom,96,int(dpi)));
}
static bool screensEmpty(){return !setup&&page==1&&!workspace_live&&!can_send;}
static void relayout(){
    RECT r{};if(!GetClientRect(window,&r))return;
    int viewTop=0,viewBottom=0;
    if(!setup&&page==3){settingsView(r,viewTop,viewBottom);settingsScroll=std::clamp(settingsScroll,0,settingsMax());}
    if(!setup)r.right-=S(SIDE);
    for(auto&p:placements){
        int x=S(p.x),y=p.bottom?r.bottom-S(p.bottom+p.h):S(p.y),width=S(p.w),height=S(p.h);
        bool settingsItem=false;
        if(!setup){
            const int id=GetDlgCtrlID(p.c);
            // One header row, the same as the Mac: the page title, the status pill right after
            // it (a button that opens the connection details), and the stop button at the right.
            // An error gets one line under the row.
            if(p.c==page_title||p.c==badge){
                HDC measure=GetDC(window);SIZE size{};
                auto old=SelectObject(measure,p.c==badge?font:title);
                auto label=text(p.c);GetTextExtentPoint32W(measure,label.c_str(),int(label.size()),&size);
                if(p.c==badge){
                    auto heading=text(page_title);SIZE titleSize{};SelectObject(measure,title);
                    GetTextExtentPoint32W(measure,heading.c_str(),int(heading.size()),&titleSize);
                    x=S(20)+titleSize.cx+S(12);y=S(23);width=size.cx+S(34);height=S(26);
                }else{y=S(24);width=size.cx+S(8);height=S(40);}
                SelectObject(measure,old);ReleaseDC(window,measure);
            }
            if(p.c==state_label){y=S(70);height=S(20);width=S(520);}
            if(id==34||id==35){x=S(id==34?20:386);y=S(180);width=S(354);height=S(WorkspaceUI::cardHeight);}
            if(id==45||id==46){x=S(id==45?23:176);y=S(150);width=S(150);height=S(30);}
            if(id==37){x=S(386);y=S(266);width=S(354);height=S(44);}
            if(p.c==screen_info&&workspace_live)y=S(312);
            if(p.c==screen_info&&!workspace_live)y=S(page==1?274:319);
            if(p.c==home_help)y=S(235);
            if(screensEmpty()){
                if(p.c==screen_hint){x=S(36);y=S(150);width=S(680);}
                if(id==39){x=S(226);y=S(240);width=S(230);height=S(32);}
            }
            if(p.c==btn_stop){x=S(564);y=S(27);width=S(176);height=S(34);}
            if(p.c==btn_start||p.c==btn_refresh)y=S(271);
            if(p.c==btn_refresh)x=S(362);

            if(page==0&&GetDlgCtrlID(p.c)==38){y=S(266);x=S(20);}
            if(p.c==transfer_state&&page==0)y=S(466);
            if((p.c==home_pair||p.c==transfer_state)&&page==0&&manualInfoRow())y+=S(52);
            if(p.c==screen_info&&page==0)height=S(workspace_live?144:132);
            else if(p.c==screen_info||p.c==diag_edit)height=std::max(S(85),int(r.bottom)-y-S(126));
            if(contains(out_controls,p.c)){
                y+=S(60);
                if(!pairForm&&hasPeers&&p.y>=298)y-=S(44);
            }
            if(!pairForm&&hasPeers){
                if(p.c==out_peer||p.c==out_controls[5]||id==27)y=S(layout::homeTop(layout::homePeers));
                if(p.c==out_ip||p.c==out_controls[0])y=S(layout::homeTop(layout::homeAddress));
                if(p.c==out_info){
                    y=S(manual?layout::homeTop(layout::homeInfo):layout::homeInfoAutomatic());width=S(720);
                    if(manual&&!outMessage)height=0;
                }
            }
            if(GetDlgCtrlID(p.c)==49||p.c==manualAddress)y=S(pairForm?layout::homeFormPairToggle:layout::homeTop(layout::homeManual));
            if(p.c==out_info&&pairForm)y=S(layout::homeFormInfo);
            if(p.c==transfer_state&&page==0&&pairForm)y=S(507);
            if(contains(quick_controls,p.c))y+=S(16);
            if(p.c==peers||p.c==btn_revoke)y=S(p.c==peers?268:266);
            if(p.c==startup){x=S(36);y=S(252);width=S(460);}
            if(p.c==check_update){y=S(248);x=S(540);}
            if(page==3){
                int sx=-1,sy=0,sw=-1,sh=-1;
                if(settingsSlot(p.c,sx,sy,sw,sh)){
                    settingsItem=true;
                    if(sx>=0)x=S(sx);
                    if(sw>=0)width=S(sw);
                    if(sh>=0)height=S(sh);
                    y=S(sy-settingsScroll);
                }
            }
            if(p.c==diagNote&&diagnostic==0)y=S(302);
            if(p.c==diag_edit){x=S(36);y=S(diagnostic==0?335:259);width=r.right-S(72);height=std::max(S(80),int(r.bottom)-y-S(150));}
            // Expand paired cards and tabs together. Keep fixed form rows centered.
            const int extra=std::max(0,int(r.right)-S(760));
            if(p.c==diag_edit){ /* already inset */ }
            else if(id==45||id==46){ /* the role switch stays at the left edge */ }
            else if(id>=60&&id<=66){
                const int i=id<64?id-60:id-64;
                const auto row=layout::hstack(S(20),r.right-2*S(20),S(4),id<64?4:3);
                x=row[i].x;width=row[i].width;
            }else if(id>=40&&id<=44){
                const auto row=layout::hstack(S(20),r.right-2*S(20),S(4),5);
                x=row[id-40].x;width=row[id-40].width;
            }else if(id==34||id==35||id==37){
                width=(r.right-2*S(20)-S(WorkspaceUI::gutter))/2;
                x=(id==46||id==35||id==37)?r.right-S(20)-width:S(20);
            }else if(width==S(720))width+=extra;
            else if(p.c==detail_button||p.c==btn_stop)x+=extra;
            else if(y>=S(136)||settingsItem)x+=extra/2;
            if(id>=40&&id<=44){x=S(16);y=S(16+40*sidebarSlot(id));width=S(SIDE-32);height=S(34);}
            else if(p.c==heroView){x=S(SIDE+10);y=S(HERO_TOP);width=int(r.right)+S(SIDE)-S(10)-x;height=S(HERO_HEIGHT);}
            else{
                x+=S(SIDE);
                if(page==0&&!p.bottom&&y>=S(136))y+=S(heroShift());
                if(p.c==notice&&text(notice).empty())height=0;
                if(p.c==hint_label&&footerInline()){y=int(r.bottom)-S(12+26);width=S(530)+extra;}
            }
        }
        // Cut settings controls at the edges of the scrolling area, so they never cover the
        // page header or the footer. The cut is set before the move, and the move copies no
        // old pixels: otherwise a control scrolled under the header leaves its picture there.
        // A control that is not wholly inside the scrolling area moves outside the window. A
        // window region does not help: the window still leaves out the control's whole
        // rectangle when it repaints, so the part cut off kept old pixels over the header or
        // footer (2026-12-31 Windows runs, for empty and for partial regions). The control
        // stays visible, so Tab still reaches it and revealSetting scrolls it into view.
        const bool clipped=contains(clippedControls,p.c);
        if(settingsItem&&(y<viewTop||y+height>viewBottom)){y=-S(4000)-height;settingsItem=false;}
        if(settingsItem){
            const int top=std::max(0,viewTop-y),bottom=std::max(top,std::min(height,viewBottom-y));
            if(top==0&&bottom==height){
                if(clipped){SetWindowRgn(p.c,nullptr,FALSE);clippedControls.erase(std::find(clippedControls.begin(),clippedControls.end(),p.c));}
            }else{
                SetWindowRgn(p.c,CreateRectRgn(0,top,width,bottom),FALSE);
                if(!clipped)clippedControls.push_back(p.c);
            }
        }else if(clipped){
            SetWindowRgn(p.c,nullptr,FALSE);
            clippedControls.erase(std::find(clippedControls.begin(),clippedControls.end(),p.c));
        }
        if(!setup&&isEdit(p.c)){
            auto at=std::find_if(fieldFrames.begin(),fieldFrames.end(),[&](auto& f){return f.first==p.c;});
            const RECT frame{x,y,x+width,y+height};
            if(at==fieldFrames.end())fieldFrames.push_back({p.c,frame});else at->second=frame;
            if(p.c!=out_code&&y>-S(4000)){
                const bool multi=GetWindowLongPtrW(p.c,GWL_STYLE)&ES_MULTILINE;
                const int line=S(20),inset=multi?S(6):std::max(S(2),(height-line)/2);
                x+=S(8);width-=S(multi?10:16);y+=inset;height-=2*inset;
            }
        }
        SetWindowPos(p.c,nullptr,x,y,width,height,SWP_NOZORDER|SWP_NOACTIVATE|SWP_NOCOPYBITS);
    }
    if(!setup)sizePeerCards();
    // Cuts changed without a redraw above: repaint the page and every control once.
    RedrawWindow(window,nullptr,nullptr,RDW_INVALIDATE|RDW_ERASE|RDW_ALLCHILDREN);
}
static void scrollSettings(int to){
    to=std::clamp(to,0,settingsMax());
    if(to==settingsScroll)return;
    settingsScroll=to;relayout();
    RedrawWindow(window,nullptr,nullptr,RDW_INVALIDATE|RDW_ERASE|RDW_ALLCHILDREN|RDW_UPDATENOW);
}
// Keyboard users: scroll the focused settings control into view.
static void revealSetting(HWND c){
    int x=-1,y=0,w=-1,h=0;
    if(page!=3||!settingsSlot(c,x,y,w,h))return;
    RECT r{};GetClientRect(window,&r);int top,bottom;settingsView(r,top,bottom);
    const int viewTop=MulDiv(top,96,int(dpi)),viewBottom=MulDiv(bottom,96,int(dpi));
    if(y-settingsScroll<viewTop)scrollSettings(y-viewTop-12);
    else if(y+h-settingsScroll>viewBottom)scrollSettings(y+h-viewBottom+12);
}
// Scroll an opened card into view: its bottom if it fits, otherwise its title row at the top.
static void revealCard(int section){
    RECT r{};GetClientRect(window,&r);int top,bottom;settingsView(r,top,bottom);
    const int viewTop=MulDiv(top,96,int(dpi)),viewBottom=MulDiv(bottom,96,int(dpi));
    const int cardTop=settingsTops[section],cardBottom=cardTop+settingsHeights[section];
    if(cardBottom-settingsScroll<=viewBottom)return;
    scrollSettings(std::min(cardBottom-viewBottom+12,cardTop-viewTop-12));
}
static void updateAnimation();
static void apply_view(){
    if(setup)return;
    outbound=page==0&&!workspace_live&&!receive_selected&&!can_send; diag=page==4;
    auto show=[](HWND c,bool yes){ShowWindow(c,yes?SW_SHOWNA:SW_HIDE);};
    for(int i=0;i<5;i++){ShowWindow(pages[i],sidebarVisible(40+i)?SW_SHOWNA:SW_HIDE);InvalidateRect(pages[i],nullptr,TRUE);}
    {const wchar_t* names[]={WorkspaceUI::home,WorkspaceUI::displays,WorkspaceUI::devices,WorkspaceUI::settings,WorkspaceUI::diagnostics};
     if(page>=0&&page<5)SetWindowTextW(page_title,names[page]);}
    // No role switch since 0.15: standby receives, the form below controls another computer.
    for(auto c:roles)show(c,false);
    // Standby that a person stopped comes back only from this button.
    const bool host=page==0&&!standby_on&&!session_busy&&!workspace_live&&hasPeers;
    show(btn_start,host);
    show(btn_refresh,false);
    // Home opens Devices through the pairing code button.
    show(home_pair,page==0&&!session_busy&&!workspace_live);
    show(btn_stop,session_busy);
    // The status pill opens the details, the same as the Mac, so there is no separate button.
    show(detail_button,false);
    show(state_label,setup||headerAlert);show(next_label,setup);
    show(heroView,page==0);
    show(screen_hint,page==1||(!page&&workspace_live));
    for(auto c:out_controls)show(c,outbound);
    show(manualAddress,outbound&&hasPeers&&!pairForm&&!session_busy);
    for(HWND c:{out_ip,out_controls[0]})show(c,outbound&&(manual||pairForm||!hasPeers));
    set(manualAddress,manual?"改用自動偵測":WorkspaceUI::utf8::manualAddress);
    for(int id=64;id<=67;++id){
        HWND b=GetDlgItem(window,id);
        show(b,diag&&(id!=67||diagnostic==2));
        InvalidateRect(b,nullptr,TRUE);
    }
    const bool settings=page==3;
    show(sectionTitle,settings);
    show(sectionInput,settings);
    for(int i=76;i<=86;i++)show(GetDlgItem(window,i),settings);
    show(GetDlgItem(window,68),diag);
    SetDlgItemTextW(window,68,diagnostic==0?WorkspaceUI::inspectDebug:diagnostic==1?WorkspaceUI::refreshNetwork:WorkspaceUI::refresh);
    show(sectionDisplay,settings);
    show(sectionFiles,settings);
    show(sectionNote,settings);
    show(displayNote,settings);
    for(int i=87;i<=94;i++)show(GetDlgItem(window,i),diag&&diagnostic==0);
    show(diagTitle,diag);show(diagNote,diag);
    SetWindowTextW(diagTitle,diagnostic==0?L"連線與本機狀態":diagnostic==1?WorkspaceUI::network:WorkspaceUI::reportTitle);
    SetWindowTextW(diagNote,diagnostic==0?L"顯示目前的連線、輸入權限和可用螢幕。":diagnostic==1?
        L"系統列出的網路介面與位址。已啟用不代表正在使用。":WorkspaceUI::reportHint);
    const bool code=outbound&&(pairForm||!hasPeers);
    for(auto c:{out_controls[2],out_code,GetDlgItem(window,26)})show(c,code);
    for(auto c:{out_controls[5],out_peer,GetDlgItem(window,27)})show(c,outbound&&hasPeers);
    show(GetDlgItem(window,49),outbound&&hasPeers&&!session_busy);
    set(GetDlgItem(window,49),pairForm?"收起配對碼":"配對其他裝置…");
    for(auto c:quick_controls)show(c,page==2&&pairing_open);
    for(HWND c:{pair_title,summary_label,btn_pair_show})show(c,page==2);
    // 已配對裝置與移除不藏在進階裡，連線中也能移除；進階展開時沿用原位置。
    show(btn_pair_enter,page==2&&!pairing_open);EnableWindow(btn_pair_enter,!session_busy&&!workspace_live);
    for(HWND c:{peers,btn_revoke})show(c,page==2&&!pairing_open&&hasPeers);
    const bool controls=page==1||(page==0&&workspace_live);
    // 螢幕頁不再顯示版本／位址／螢幕的診斷文字框——這些資訊改放在設定頁底部的診斷區；
    // 螢幕頁只保留排列畫布（控制項 37，連線後出現）與說明文字，與 Mac 的螢幕頁一致。
    show(screen_info,(page==0&&workspace_live)||host||(page==0&&can_send));
    show(GetDlgItem(window,37),controls&&workspace_live);
    show(GetDlgItem(window,38),can_send&&(page==1||page==0));
    // 「設定延伸桌面…」只留設定頁的「畫面與延伸桌面」區（有區塊標題與說明），不再於螢幕頁重複出現。
    // 「設定延伸桌面…」只在「螢幕」頁：它和螢幕排列是同一件事；設定頁的說明指向這裡。
    show(GetDlgItem(window,39),page==1&&!workspace_live);
    show(screens_empty,screensEmpty());show(GetDlgItem(window,57),screensEmpty());
    for(int id=34;id<=36;id++)show(GetDlgItem(window,id),controls&&workspace_live);
    show(home_help,page==0&&!workspace_live);
    show(diag_edit,diag);
    for(int id=50;id<=52;++id)show(GetDlgItem(window,id),settings);
    show(startup,settings);show(status_hud,settings);show(clipboard_note,settings);show(settings_help,settings);show(check_update,settings);
    show(sectionDiag,settings);show(diag_summary,settings);show(GetDlgItem(window,55),settings);show(sectionAbout,settings);show(about_version,settings);
    const bool files=settings||(page==0&&canTransfer);
    show(transfer_state,files);
    show(GetDlgItem(window,31),files&&legacyFile);show(GetDlgItem(window,32),files&&legacyFile);
    for(int i=0;i<layout::settingsCount;++i){
        HWND toggle=GetDlgItem(window,150+i);
        show(toggle,settings&&layout::settingsCollapsible[i]);InvalidateRect(toggle,nullptr,FALSE);
    }
    // The toggle draws these cards' icon and title itself, so the static titles stay hidden.
    {const HWND titles[]={sectionTitle,sectionInput,sectionDisplay,sectionFiles,sectionDiag,sectionAbout};
     for(int i=0;i<layout::settingsCount;++i)if(layout::settingsCollapsible[i])show(titles[i],false);}
    // A collapsed card keeps only its title row; what it holds is hidden, so Tab skips it.
    if(settings)for(auto& p:placements)if(settingsCollapsedMember(p.c))show(p.c,false);
    relayout();InvalidateRect(window,nullptr,TRUE);
    updateAccessibility();
    updateAnimation();
}
// 啟用 Windows 視覺樣式（comctl32 v6），不需要資源檔：借用 shell32.dll 內建的相容性資訊清單。
// 失敗時控制項維持傳統外觀，功能不受影響。
static void enable_visual_styles(){
    wchar_t dir[MAX_PATH];UINT n=GetSystemDirectoryW(dir,MAX_PATH);if(!n||n>=MAX_PATH)return;
    ACTCTXW ctx={};ctx.cbSize=sizeof(ctx);ctx.lpSource=L"shell32.dll";ctx.lpAssemblyDirectory=dir;ctx.lpResourceName=MAKEINTRESOURCEW(124);
    ctx.dwFlags=ACTCTX_FLAG_RESOURCE_NAME_VALID|ACTCTX_FLAG_ASSEMBLY_DIRECTORY_VALID|ACTCTX_FLAG_SET_PROCESS_DEFAULT;
    HANDLE handle=CreateActCtxW(&ctx);
    if(handle==INVALID_HANDLE_VALUE){ // 程序已有預設內容時改為在本執行緒啟用，且不再停用
        ctx.dwFlags&=~(DWORD)ACTCTX_FLAG_SET_PROCESS_DEFAULT;handle=CreateActCtxW(&ctx);
        if(handle==INVALID_HANDLE_VALUE)return;ULONG_PTR cookie=0;if(!ActivateActCtx(handle,&cookie))return;
    }
    LoadLibraryW(L"comctl32.dll");
}
static NOTIFYICONDATAW tray={};
static std::string transfer_token,workspace_token;
// The paste window's transfer, and a failed one the person closed.
static std::string paste_transfer,paste_closed;static bool paste_failed=false;
static COLORREF mix(COLORREF a,COLORREF b,double t){return RGB(int(GetRValue(a)+(GetRValue(b)-GetRValue(a))*t),int(GetGValue(a)+(GetGValue(b)-GetGValue(a))*t),int(GetBValue(a)+(GetBValue(b)-GetBValue(a))*t));}
// 取消 stops the paste on both computers; 關閉 only hides a failure.
static void pasteButton(){
    if(paste_failed)paste_closed=paste_transfer;
    else if(!paste_transfer.empty())result(call("{\"op\":\"paste_cancel\",\"transfer\":"+quote(paste_transfer)+"}"));
    sharescreen::pastepanel::hide();
}
static void showPaste(const std::string& status){
    auto phase=field(status,"paste_phase");
    paste_transfer=field(status,"paste_transfer");paste_failed=phase=="failed";
    if(phase.empty()||(paste_failed&&paste_transfer==paste_closed)){sharescreen::pastepanel::hide();return;}
    sharescreen::pastepanel::Model model;
    model.title=wide(field(status,"paste_title"));model.detail=wide(field(status,"paste_detail"));model.failed=paste_failed;
    auto fraction=field(status,"paste_fraction");model.fraction=fraction.empty()?-1:atof(fraction.c_str());
    sharescreen::pastepanel::Look look;
    look.body=font;look.head=head;look.fill=panelColor;look.ink=inkColor;look.muted=mutedColor;look.accent=accentColor;
    look.track=systemContrast?GetSysColor(COLOR_BTNFACE):mix(panelColor,inkColor,0.16);
    look.line=systemContrast?GetSysColor(COLOR_WINDOWTEXT):mix(panelColor,inkColor,0.3);
    sharescreen::pastepanel::show(model,look,dpi,pasteButton);
}
// The latest file problem, kept on screen while a received file waits.
static std::string last_file_notice;
// Read-only view of the arrangement the controller set; editing happens on the controller.
namespace preview {
struct Screen{int x,y,w,h;std::wstring name;};
static std::vector<Screen> screens;
static std::string shown;
static bool load(const std::string& status){
    std::vector<Screen> next;std::string key;
    for(int i=0;i<8;i++){
        auto rect=field(status,("rect"+std::to_string(i)).c_str()),name=field(status,("name"+std::to_string(i)).c_str());
        Screen s{};std::istringstream in(rect);
        if(!(in>>s.x>>s.y>>s.w>>s.h)||s.w<=0||s.h<=0)break;
        s.name=wide(name);next.push_back(s);key+=rect+"\n"+name+"\n";
    }
    if(key==shown)return false;
    shown=key;screens=next;return true;
}
static void paint(const DRAWITEMSTRUCT& item){
    auto dc=item.hDC;RECT box=item.rcItem;
    FillRect(dc,&box,canvasBrush);
    const int saved=SaveDC(dc);SelectObject(dc,font);SetBkMode(dc,TRANSPARENT);
    if(screens.empty()){
        SetTextColor(dc,mutedColor);
        DrawTextW(dc,L"排列由主控端設定",-1,&box,DT_LEFT|DT_VCENTER|DT_SINGLELINE|DT_NOPREFIX);
        RestoreDC(dc,saved);return;
    }
    int l=screens[0].x,t=screens[0].y,r=l,b=t;
    for(auto&s:screens){l=std::min(l,s.x);t=std::min(t,s.y);r=std::max(r,s.x+s.w);b=std::max(b,s.y+s.h);}
    const double scale=std::min(double(box.right-box.left-S(4))/(r-l),double(box.bottom-box.top-S(4))/(b-t));
    const int ox=box.left+(box.right-box.left-int((r-l)*scale))/2,oy=box.top+(box.bottom-box.top-int((b-t)*scale))/2;
    auto fill=CreateSolidBrush(panelColor);auto pen=CreatePen(PS_SOLID,S(1),lineColor);
    SelectObject(dc,fill);SelectObject(dc,pen);SetTextColor(dc,inkColor);
    for(auto&s:screens){
        RECT cell{ox+int((s.x-l)*scale),oy+int((s.y-t)*scale),0,0};
        cell.right=cell.left+std::max(2,int(s.w*scale)-S(2));cell.bottom=cell.top+std::max(2,int(s.h*scale)-S(2));
        Rectangle(dc,cell.left,cell.top,cell.right,cell.bottom);
        DrawTextW(dc,s.name.c_str(),-1,&cell,DT_CENTER|DT_VCENTER|DT_SINGLELINE|DT_END_ELLIPSIS|DT_NOPREFIX);
    }
    RestoreDC(dc,saved);DeleteObject(fill);DeleteObject(pen);
}
}
// Polls quickly only while something Rust cannot announce is in progress (Task 5.2).
static void retime(){
    if(!window)return;
    const UINT every=sharescreen::rpc::refreshInterval(pairing_open||outbound||switching.deadline!=0||op_active||setup);
    if(every!=refreshEvery){refreshEvery=every;SetTimer(window,1,every,nullptr);}
}
static void refresh(bool explicitReport=false){retime();auto status=call("{\"op\":\"status\"}");set(state_label,field(status,"state_label"));
    if(setup){ // 安裝模式：標題由 Rust 依 fresh/update/--uninstall 給予；這裡只填細節與按鈕可見性
        auto error=field(status,"error");set(details,error.empty()?field(status,"details"):error);
        bool installed=flag(status,"installed");
        bool uninstall=flag(status,"uninstall_mode");
        ShowWindow(btn_install,uninstall?SW_HIDE:SW_SHOW);
        ShowWindow(btn_launch,(installed&&!uninstall)?SW_SHOW:SW_HIDE);
        if(!error.empty())set(notice,error);
        return;
    }
    bool paired=flag(status,"paired"),sharing=flag(status,"sharing"),stopping=flag(status,"stopping");
    bool fatal=flag(status,"fatal");
    if(fatal!=headerAlert){headerAlert=fatal;apply_view();}
    // 狀態顏色：需要處理（橘）優先於共享中（綠），其餘用系統文字色。
    // 待機但尚未連上任何對端（可被連入卻還沒人連）也用橘色，與 Mac 一致，避免「等待連線」被誤讀為已就緒；
    // 綠色只保留給真的連上：out_connected（本機主控外連）或有進行中的會話（workspace_token 非空）。
    const bool peerLive=flag(status,"out_connected")||(sharing&&!stopping&&!field(status,"workspace_token").empty());
    // Status tones: warn on its tint while waiting or failing, ok on its tint once connected,
    // muted on the well otherwise.
    const bool warning=fatal||(sharing&&!stopping&&!peerLive),linked=sharing&&!stopping;
    COLORREF colour=systemContrast?inkColor:warning?rgb24(palette->warn):linked?rgb24(palette->ok):mutedColor;
    const COLORREF tint=systemContrast?panelColor:warning?rgb24(palette->warnTint):linked?rgb24(palette->okTint):wellColor;
    if(colour!=state_colour||tint!=stateTint){state_colour=colour;stateTint=tint;InvalidateRect(state_label,nullptr,TRUE);InvalidateRect(badge,nullptr,TRUE);}
    // 通知區提示文字跟著狀態；視窗縮到通知區時滑鼠移上去就知道目前情況。
    {auto label=field(status,"state_label");if(label!=tray_state&&tray.hWnd){tray_state=label;auto tip=wide("ShareScreen — "+label);tip.resize(std::min<size_t>(tip.size(),120));wcscpy_s(tray.szTip,tip.c_str());tray.uFlags=NIF_MESSAGE|NIF_ICON|NIF_TIP;Shell_NotifyIconW(NIM_MODIFY,&tray);}}
    // 配對區塊只在配對進行中展開。
    {auto phase=field(status,"pair_phase");bool open=phase=="offering"||phase=="pending"||phase=="approving";if(open!=pairing_open){pairing_open=open;if(open)page=2;apply_view();}}
    set(btn_pair_show,WorkspaceUI::utf8::showCode);
    EnableWindow(btn_start,(paired&&!sharing&&!stopping)?TRUE:FALSE);EnableWindow(btn_stop,(sharing||stopping)?TRUE:FALSE);
    bool busy=flag(status,"out_busy");
    bool waiting=switching.deadline!=0;
    auto decision=switching.poll(GetTickCount64(),sharing||stopping||busy,
        fatal||!field(status,"error").empty()||!view(status).has("sharing"));
    if(decision==sharescreen::Decision::cancel){
        cancel_role();set(notice,"未確認先前控制已釋放，已取消切換。");
    }else if(decision==sharescreen::Decision::run){
        auto command=pending_role;cancel_role();result(call(command));
    }
    EnableWindow(btn_stop,sharing||stopping||busy||waiting);
    if(waiting||pairing_open)EnableWindow(btn_start,FALSE);
    transfer_token=",\"expected_session\":"+quote(field(status,"transfer_session"))+",\"expected_receipt\":"+quote(field(status,"transfer_receipt"));
    bool received=[&]{auto r=view(status).number("receipt");return !r.empty()&&r!="0";}();
    EnableWindow(GetDlgItem(window,31),received);EnableWindow(GetDlgItem(window,32),received);
    if(legacyFile!=received){legacyFile=received;apply_view();}
    {
        // Progress first, then the first received file, then the latest notice.
        auto file=field(status,"file_notice"),progress=field(status,"file_progress"),label=field(status,"file_label");
        if(!file.empty())last_file_notice=file;
        if(!received&&progress.empty()&&file.empty()&&last_file_notice.empty())set(transfer_state,"在一台電腦複製檔案，到另一台貼上，貼上時才傳送。Mac 控制本機時有效，需在兩端啟用共用剪貼簿。");
        else set(transfer_state,!progress.empty()?progress:received?(last_file_notice.empty()?label:label+"："+last_file_notice):last_file_notice);
        if(!received&&progress.empty())last_file_notice.clear();
    }
    showPaste(status);
    workspace_token=field(status,"workspace_token");
    bool live=sharing&&!stopping&&!workspace_token.empty();
    // Idle standby is not a session: the form for controlling another computer stays usable.
    bool active=busy||live||stopping||waiting;
    bool videoAllowed=flag(status,"can_share");
    bool receiving=live;
    if(standby_on!=(sharing&&!stopping)){standby_on=sharing&&!stopping;apply_view();}
    bool transfer=flag(status,"transfer")||received;
    if(hasPeers!=paired||canTransfer!=transfer||workspace_live!=live||session_busy!=active||can_send!=videoAllowed||receive_selected!=receiving){
        if(hasPeers!=paired||active)pairForm=false;
        if(!active&&!manual&&paired)SetWindowTextW(out_ip,L"");
        hasPeers=paired;canTransfer=transfer;
        workspace_live=live;session_busy=active;can_send=videoAllowed;receive_selected=receiving;apply_view();
    }
    {
        const bool outConnected=flag(status,"out_connected");
        const bool inputActive=flag(status,"input_active");
        auto next=receive_selected?sharescreen::receiverConnection(live,sharing&&!stopping,field(status,"pair_phase"),wide(field(status,"pair_peer")),inputActive)
            :sharescreen::controllerConnection(hasPeers?chosenPeer():L"",paired,busy||waiting,outConnected);
        const int at=receive_selected?sharescreen::receiverStage(paired,live):sharescreen::controllerStage(paired,outConnected);
        if(next.peer!=link.peer||next.link!=link.link||next.label!=link.label||next.hint!=link.hint||at!=stageAt||linkReceiver!=receive_selected){
            link=next;stageAt=at;linkReceiver=receive_selected;
            SetWindowTextW(heroView,heroText().c_str());InvalidateRect(heroView,nullptr,FALSE);
        }
    }
    for(auto c:roles)EnableWindow(c,!active&&!pairing_open);
    set(home_help,videoAllowed?"分享畫面：選擇一台螢幕並確認分享":standby_on?"待機中：已配對的電腦可直接連入":hasPeers?"待機已停止：按「恢復待機」讓已配對的電腦連入":"開始使用：首次使用才需要配對碼");
    set(screen_hint,live?"顯示模式：切換外接螢幕的桌面來源":(videoAllowed?"分享畫面：選擇要傳送的本機桌面":WorkspaceUI::utf8::screensEmptyTitle));
    EnableWindow(home_pair,!active&&!pairing_open);
    bool changing=flag(status,"changing");
    bool allowed=live&&!changing&&flag(status,"mode_access");
    bool mac=flag(status,"mac_mode");
    {   // Status capsule on changes only; the first status after start sets the baseline.
        static int seenExtended=-1,seenInput=-1;
        const int extended=live&&mac?1:0,input=flag(status,"input_active")?1:0;
        const wchar_t* message=nullptr;
        if(seenExtended>=0&&extended!=seenExtended)message=extended?L"延伸桌面已開啟":L"延伸桌面已關閉";
        else if(seenInput>=0&&input!=seenInput)message=input?L"Mac 開始控制這台電腦":L"控制已停止，輸入已釋放";
        seenExtended=extended;seenInput=input;
        if(message)sharescreen::hud::show(message,dpi,font,inkColor,canvasColor);
    }
    if(macSelected!=mac){
        macSelected=mac;
        for(int id:{34,35})InvalidateRect(GetDlgItem(window,id),nullptr,TRUE);
    }
    EnableWindow(GetDlgItem(window,34),allowed&&mac);
    EnableWindow(GetDlgItem(window,35),allowed&&!mac);
    SetDlgItemTextW(window,34,(std::wstring(live&&!mac&&!changing?L"✓ ":L"")+WorkspaceUI::windowsMode).c_str());
    SetDlgItemTextW(window,35,(std::wstring(live&&mac&&!changing?L"✓ ":L"")+WorkspaceUI::macMode).c_str());
    if(preview::load(status))InvalidateRect(GetDlgItem(window,37),nullptr,FALSE);
    bool sending=flag(status,"sending");
    EnableWindow(GetDlgItem(window,38),flag(status,"can_share"));
    set(GetDlgItem(window,38),sending?"停止分享本機畫面":"分享本機畫面…");
    auto monitors=field(status,"details");
    if(busy)monitors=sending?"正在傳送選定的本機畫面：1080p，H.264 最高 60 fps（舊版 Mac 為 30 fps）／JPEG 最高 24 fps":"請選「分享本機畫面」並確認要分享的螢幕。 "+field(status,"send_error");
    if(flag(status,"out_connected")&&!videoAllowed)monitors="本次未開放畫面分享。請對方在「接受控制」勾選接收畫面，重新共享後再連線。";
    if(startNotice){
        const auto state=field(status,"state");
        if(sharing&&!state.empty()&&state!="starting"){startNotice=false;set(notice,"");}
    }
    set(screen_info,monitors.empty()?"請先開始共享，再查看本機位址與活動螢幕。":monitors);
    // 設定頁診斷卡：原始的版本／可用位址／螢幕摘要（待機時含版本行）；安裝與版本卡取出版本那一行。
    set(diag_summary,field(status,"details"));
    {auto d=field(status,"details");auto p=d.find("版本");std::string ver;if(p!=std::string::npos){auto e=d.find('\n',p);ver=d.substr(p,e==std::string::npos?std::string::npos:e-p);}set(about_version,ver.empty()?"ShareScreen 工作區":ver);}
    EnableWindow(btn_pair_show,!busy&&!waiting);
    EnableWindow(btn_refresh,TRUE);
    auto info=field(status,"out_message");
    if(outMessage!=!info.empty()){outMessage=!info.empty();relayout();InvalidateRect(window,nullptr,TRUE);}
    set(out_info,info.empty()?(paired&&!pairForm?"留空自動尋找，或手動指定 IPv4。":"請對方在「接受控制」按「顯示配對碼」。"):info);
    EnableWindow(out_ip,!busy);EnableWindow(out_code,!busy);EnableWindow(out_peer,!busy);
    EnableWindow(GetDlgItem(window,26),!busy&&!sharing&&!stopping&&!waiting&&!pairing_open);
    EnableWindow(GetDlgItem(window,27),!busy&&!stopping&&!waiting&&!pairing_open&&paired);
    const bool connected=flag(status,"out_connected");
    std::string phaseLabel=fatal?WorkspaceUI::utf8::phaseDisconnected:stopping?"停止中":changing?WorkspaceUI::utf8::phaseSwitching:pairing_open?WorkspaceUI::utf8::phasePairing:
        live?WorkspaceUI::utf8::phaseConnected:connected?WorkspaceUI::utf8::phaseControlling:busy?WorkspaceUI::utf8::phaseConnecting:sharing?WorkspaceUI::utf8::phaseWaiting:paired?WorkspaceUI::utf8::linkNone:WorkspaceUI::utf8::phaseUnpaired;
    {auto before=text(badge);set(badge,phaseLabel);
     if(text(badge)!=before){relayout();accName(badge,(std::wstring(WorkspaceUI::details)+L"："+text(badge)).c_str());}}
    if(!fatal&&busy)set(state_label,connected?WorkspaceUI::utf8::readyToControl:WorkspaceUI::utf8::connectingDevice);
    if(!fatal&&live)set(state_label,changing?WorkspaceUI::utf8::switchingMode:mac?WorkspaceUI::utf8::macModeActive:WorkspaceUI::utf8::windowsMode);
    set(hint_label,connected?"Esc 暫停鍵鼠控制。關閉工作區會縮小到通知區。":live?"按「停止共享」即可恢復本機操作。關閉工作區不會中斷連線。":"關閉視窗會縮小到通知區，共享不會中斷。");

    // 下一步指引以 manager 的真實狀態為準（Rust next_step 欄位本機推導），避免只因程序已啟動就宣稱就緒。
    std::string next=field(status,"next_step");
    if(next.empty()){
        if(sharing&&!stopping)next="共享進行中；要恢復本機操作請按「停止共享」。";
        else if(!field(status,"pair_request").empty())next="有裝置要求配對。確認是你剛在另一台電腦發起的，再按「允許此裝置」。";
        else if(field(status,"pair_status")=="正在完成配對")next="正在完成配對；完成後即可開始共享。";
        else if(field(status,"pair_status")=="配對完成")next="配對完成；之後按「開始共享」即可。";
        else if(!paired)next="下一步：按「顯示配對碼」，在另一台輸入後，回到這裡按「允許此裝置」。";
        else next="下一步：按「開始共享」，再到主控電腦按「連線到裝置」。";
    }
    if(!session_busy&&!pairing_open&&!fatal){
        set(state_label,paired?WorkspaceUI::utf8::notConnectedToDevice:"尚未配對");
        if(!page)next=receive_selected?(paired?"準備好後按「開始共享」，等待另一台電腦連線。":"先顯示配對碼，讓對方加入這台電腦。"):(paired?"選擇已配對裝置後按「連線到裝置」，自動偵測位址。":"對方按「顯示配對碼」後，輸入對方位址與六位配對碼。");
        else if(page==1)next="已連線時可選擇顯示模式或分享畫面。";
    }else if(busy)next=info;
    if(live&&!fatal)next=changing?"正在切換顯示模式…":allowed?"已連線。可切換顯示模式。":"已連線。要切換模式，請在主控電腦開啟「允許對方切換顯示模式」。";
    if(!fatal&&!changing&&!stopping){
        if(page==3)next="所有設定都在這一頁，可用滑鼠滾輪往下捲動。";
        if(page==4)next="檢查連線與畫面，或在「除錯」複製診斷摘要。";
    }
    set(next_label,next);
    auto trusted=field(status,"trusted");int count=0;for(size_t p=0;p<trusted.size();){count++;auto e=trusted.find('\n',p);if(e==std::string::npos)break;p=e+1;}
    if(paired)set(summary_label,"已配對 "+std::to_string(count)+" 台裝置。只有已配對的裝置能控制這台電腦。");
    else set(summary_label,"尚未配對。配對完成前，沒有任何電腦能控制這台電腦。");
    // 快速配對區塊：配對碼只顯示在大字欄位、等待訊息、允許／拒絕按鈕（權杖綁定畫面顯示的要求）
    set(pair_code_edit,field(status,"pair_code"));
    auto peer=field(status,"pair_peer");set(pair_peer_label,peer.empty()?"目前沒有等待核准的裝置":("等待核准的裝置："+peer));
    set(pair_status_label,field(status,"pair_status"));if(!field(status,"pair_code").empty()&&field(status,"pair_request").empty()&&field(status,"pair_detail").empty())set(pair_detail_label,"在另一台電腦輸入這六位數字，兩分鐘內有效");else set(pair_detail_label,field(status,"pair_detail"));
    auto request=field(status,"pair_request");shown_request=request;
    // 有裝置 等待允許時，把視窗帶到前面並在通知區提示一次；視窗縮在通知區時很容易沒看到。
    if(!request.empty()&&request!=announced_request){announced_request=request;page=2;apply_view();
        ShowWindow(window,SW_RESTORE);SetForegroundWindow(window);FlashWindow(window,TRUE);
        if(tray.hWnd){tray.uFlags=NIF_MESSAGE|NIF_ICON|NIF_TIP|NIF_INFO;wcscpy_s(tray.szInfoTitle,L"有裝置要求配對");wcscpy_s(tray.szInfo,L"請在 ShareScreen 視窗確認裝置名稱，再按「允許此裝置」。");tray.dwInfoFlags=NIIF_INFO;Shell_NotifyIconW(NIM_MODIFY,&tray);}
    }
    if(request.empty())announced_request.clear();
    BOOL pending=request.empty()?FALSE:TRUE;EnableWindow(pair_allow,pending);EnableWindow(pair_deny,pending);
    SendMessageW(startup,BM_SETCHECK,flag(status,"startup")?BST_CHECKED:BST_UNCHECKED,0);
    EnableWindow(startup,paired?TRUE:FALSE); // 未配對時不提供自動啟動勾選；不因操作配對而改動啟動偏好
    const auto trusted_names=field(status,"trusted_names");
    if(trusted+"\x1f"+trusted_names!=last_trusted){last_trusted=trusted+"\x1f"+trusted_names;
        peer_names.clear();for(size_t p=0;;){auto e=trusted_names.find('\n',p);peer_names.push_back(trusted_names.substr(p,e==std::string::npos?std::string::npos:e-p));if(e==std::string::npos)break;p=e+1;}int selected=(int)SendMessageW(peers,CB_GETCURSEL,0,0);std::string old=(selected>=0&&selected<(int)peer_fps.size())?peer_fps[(size_t)selected]:"";peer_fps.clear();size_t start=0;
        while(start<trusted.size()){auto end=trusted.find('\n',start);auto item=trusted.substr(start,end==std::string::npos?end:end-start);if(!item.empty())peer_fps.push_back(item);if(end==std::string::npos)break;start=end+1;}
        SendMessageW(out_peer,LB_RESETCONTENT,0,0);outCards.clear();
        auto chosen=field(status,"out_peer");int pick=0,index=0;
        for(const auto& fp:peer_fps){if(fp==chosen)pick=index;const auto name=(size_t)index<peer_names.size()?peer_names[(size_t)index]:std::string();index++;
            outCards.emplace_back(wide(name.empty()?"已配對裝置 "+std::to_string(index):name),wide(fp.substr(0,8)));
            SendMessageW(out_peer,LB_ADDSTRING,0,(LPARAM)(outCards.back().first+L"（"+outCards.back().second+L"）").c_str());}
        SendMessageW(out_peer,LB_SETCURSEL,pick,0);sizePeerCards();
        auto previous=std::find(peer_fps.begin(),peer_fps.end(),old);rebuild_peers(previous==peer_fps.end()?0:(int)(previous-peer_fps.begin()));
    }
    if(diag&&(explicitReport||(IsWindowVisible(window)&&!IsIconic(window)&&GetTickCount64()>=nextReport))){
        nextReport=GetTickCount64()+3000;
        auto summary=call(R"({"op":"diagnostics"})");
        auto report=field(summary,"diagnostic_summary");
        if(diagnostic==0){
            auto metrics=field(summary,"metrics");
            const char* keys[]={"rtt","sent","received","painted"};
            for(int i=0;i<4;i++){
                auto rate=field(summary,keys[i]);
                set(GetDlgItem(window,91+i),(rate.empty()?"—":rate)+(i?" fps":" ms"));
            }
            auto decode=metrics.find("解碼");
            set(diagNote,decode!=std::string::npos?metrics.substr(decode):busy?"顯示本次連線的量測值。未回報的欄位顯示破折號。":live&&mac?WorkspaceUI::utf8::metricsWaiting:WorkspaceUI::utf8::metricsIdle);
        }
        if(diagnostic==2&&!report.empty()){
            for(auto entry:{std::pair{"rtt","往返延遲 "},std::pair{"sent","送出畫面 "},std::pair{"metrics",""}}){
                auto value=field(summary,entry.first);
                if(!value.empty())report+="\n"+std::string(entry.second)+value+(entry.first==std::string("rtt")?" ms":entry.first==std::string("sent")?" fps":"");
            }
        }
        reportText.clear();
        std::istringstream lines(report);
        std::string line,visible;
        while(std::getline(lines,line)){
            if(!line.empty()&&line.back()=='\r')line.pop_back();
            reportText+=wide(line)+L"\r\n";
            bool adapter=line.rfind("Windows 介面 ",0)==0;
            if(diagnostic==2||(diagnostic==1&&adapter)||(diagnostic==0&&!adapter&&line.rfind("此摘要",0)!=0&&!(busy&&line.rfind("連線：",0)==0)))
                visible+=line+"\r\n";
        }
        if(diagnostic==0&&busy)visible=field(status,"out_message")+"\r\n"+visible;
        if(report.empty())visible="無法讀取診斷資料，稍後將自動重試。";
        else if(visible.empty())visible="尚未偵測到網路介面。";
        set(diag_edit,visible);
        EnableWindow(GetDlgItem(window,67),!reportText.empty());
    }
}
// The icon from native/app.rc at the size the system asks for; the generic one if it is missing.
static HICON app_icon(int cx,int cy){HANDLE i=LoadImageW(GetModuleHandleW(nullptr),MAKEINTRESOURCEW(1),IMAGE_ICON,GetSystemMetrics(cx),GetSystemMetrics(cy),LR_DEFAULTCOLOR);return i?(HICON)i:LoadIconW(nullptr,IDI_APPLICATION);}
static void tray_add(){tray.cbSize=sizeof(tray);tray.hWnd=window;tray.uID=1;tray.uFlags=NIF_MESSAGE|NIF_ICON|NIF_TIP;tray.uCallbackMessage=WM_APP+1;tray.hIcon=app_icon(SM_CXSMICON,SM_CYSMICON);wcscpy_s(tray.szTip,L"ShareScreen：開啟、配對或停止共享");Shell_NotifyIconW(NIM_ADD,&tray);}
// 安裝／解除安裝／開啟等耗時動作在背景執行緒執行，完成後 PostMessageW(WM_APP+2) 交還 UI 執行緒；
// worker 絕不觸碰任何控制項（僅 PostMessageW），Post 失敗時由 worker 自行釋放，避免洩漏或 use-after-free。
struct Pending{std::string json,result;};
static DWORD WINAPI op_worker(void* raw){auto* p=static_cast<Pending*>(raw);p->result=call(p->json);if(!PostMessageW(window,WM_APP+2,0,(LPARAM)p))delete p;return 0;}
static void restore_setup_buttons(){for(HWND b:{btn_install,btn_uninstall,btn_launch,btn_close})EnableWindow(b,TRUE);}
static void begin_op(const std::string& json){
    op_active=true;set(notice,"正在執行，完成（或失敗）後會在此顯示結果；期間按鈕暫停使用。");
    for(HWND b:{btn_install,btn_uninstall,btn_launch,btn_close})EnableWindow(b,FALSE);
    auto* p=new Pending();p->json=json;
    HANDLE t=CreateThread(nullptr,0,op_worker,p,0,nullptr);
    if(!t){delete p;op_active=false;restore_setup_buttons();set(notice,"無法排程背景執行，請重試。");return;}
    CloseHandle(t);
}
// GDI+ draws the anti-aliased shapes; GDI then draws the text with the window fonts.
static ULONG_PTR gdiplusToken=0;
static void roundShape(Gdiplus::Graphics& g,Gdiplus::RectF r,float radius,const COLORREF* fill,COLORREF line,float width=1,const float* dash=nullptr){
    Gdiplus::GraphicsPath path;const float d=radius*2;
    path.AddArc(r.X,r.Y,d,d,180,90);path.AddArc(r.X+r.Width-d,r.Y,d,d,270,90);
    path.AddArc(r.X+r.Width-d,r.Y+r.Height-d,d,d,0,90);path.AddArc(r.X,r.Y+r.Height-d,d,d,90,90);path.CloseFigure();
    if(fill){Gdiplus::SolidBrush brush(gp(*fill));g.FillPath(&brush,&path);}
    Gdiplus::Pen pen(gp(line),width);if(dash)pen.SetDashPattern(dash,2);g.DrawPath(&pen,&path);
}
// On whole pixels: GDI+ puts pixel centres on whole coordinates, so a 1 px line at x.5 blurs
// into two half lines (2026-12-31 Windows run).
static Gdiplus::RectF box(int left,int top,int right,int bottom){return Gdiplus::RectF(float(left),float(top),float(right-left-1),float(bottom-top-1));}
static std::wstring computerName(){wchar_t name[MAX_COMPUTERNAME_LENGTH+1]{};DWORD n=MAX_COMPUTERNAME_LENGTH+1;return GetComputerNameW(name,&n)?name:L"Windows";}
// The connection diagram on Home. It is its own owner-drawn STATIC (id 95) so screen readers
// get its text, "連線圖：…", the same as the Mac app's label.
static void paintHero(HDC dc,const RECT& heroBox){
    using namespace WorkspaceUI;
    const COLORREF hero=systemContrast?canvasColor:rgb24(palette->hero);
    const COLORREF ok=systemContrast?inkColor:rgb24(palette->ok),accentInk=systemContrast?inkColor:rgb24(palette->accentInk);
    const COLORREF idle=systemContrast?mutedColor:rgb24(palette->idle);
    const float radius=float(S(radiusCard)),line=float(S(1));
    const int devices=S(170),cx1=heroBox.left+S(20)+devices/2,cx2=heroBox.right-S(20)-devices/2;
    const int iconTop=heroBox.top+S(22),lineY=heroBox.top+S(64);
    const int lineLeft=heroBox.left+S(20)+devices+S(8),lineRight=heroBox.right-S(20)-devices-S(8);
    const int stageWidth=S(78),stageLeft=(lineLeft+lineRight)/2-3*stageWidth/2+S(8),stageY=heroBox.top+S(14);
    FillRect(dc,&heroBox,canvasBrush);
    {
        Gdiplus::Graphics g(dc);g.SetSmoothingMode(Gdiplus::SmoothingModeAntiAlias);
        roundShape(g,box(heroBox.left,heroBox.top,heroBox.right,heroBox.bottom),radius,&hero,lineColor,line);
        const float dash[]={4,3};
        // This computer: a laptop outline.
        const float stroke=float(S(2));
        roundShape(g,box(cx1-S(28),iconTop,cx1+S(28),iconTop+S(34)),float(S(4)),nullptr,inkColor,stroke);
        {Gdiplus::Pen base(gp(inkColor),stroke);g.DrawLine(&base,cx1-S(36),iconTop+S(39),cx1+S(36),iconTop+S(39));}
        // The other computer: a monitor, or a dashed placeholder when none is chosen.
        if(link.peer.empty())roundShape(g,box(cx2-S(30),iconTop,cx2+S(30),iconTop+S(40)),float(S(6)),nullptr,mutedColor,float(S(3))/2,dash);
        else{
            roundShape(g,box(cx2-S(30),iconTop,cx2+S(30),iconTop+S(34)),float(S(4)),nullptr,inkColor,stroke);
            Gdiplus::Pen stand(gp(inkColor),stroke);
            g.DrawLine(&stand,cx2,iconTop+S(34),cx2,iconTop+S(40));g.DrawLine(&stand,cx2-S(12),iconTop+S(40),cx2+S(12),iconTop+S(40));
        }
        // The line between them says how they are connected.
        using sharescreen::Link;
        if(link.link==Link::none||link.link==Link::waiting){
            Gdiplus::Pen pen(gp(mutedColor,link.link==Link::none?110:220),float(S(2)));
            const float pattern[]={4,2};pen.SetDashPattern(pattern,2);
            // Waiting: the dashes flow toward the other computer, two pattern lengths a second.
            if(link.link==Link::waiting&&heroAnimating)pen.SetDashOffset(-float(std::fmod(double(GetTickCount64())*0.012,6.0)));
            g.DrawLine(&pen,lineLeft,lineY,lineRight,lineY);
        }else{
            Gdiplus::Pen pen(gp(link.link==Link::active?accentColor:ok),float(S(link.link==Link::active?3:2)));
            pen.SetStartCap(Gdiplus::LineCapRound);pen.SetEndCap(Gdiplus::LineCapRound);
            g.DrawLine(&pen,lineLeft,lineY,lineRight,lineY);
        }
        if(link.link==Link::active){
            const int r=S(10);
            // Controlling: the cursor travels along the line and back every 4.8 seconds.
            int mx=(lineLeft+lineRight)/2;
            if(heroAnimating){
                const double u=std::fmod(double(GetTickCount64()),4800.0)/2400.0,f=u<1?u:2-u;
                mx=lineLeft+r+int(f*double(lineRight-lineLeft-2*r));
            }
            Gdiplus::SolidBrush disc(gp(panelColor));g.FillEllipse(&disc,mx-r,lineY-r,2*r,2*r);
            Gdiplus::Pen ring(gp(lineColor),line);g.DrawEllipse(&ring,mx-r,lineY-r,2*r,2*r);
            Gdiplus::PointF arrow[]={{float(mx-S(4)),float(lineY-S(6))},{float(mx-S(4)),float(lineY+S(5))},{float(mx-S(1)),float(lineY+S(2))},{float(mx+S(4)),float(lineY+S(2))}};
            Gdiplus::SolidBrush ink(gp(accentInk));g.FillPolygon(&ink,arrow,4);
        }
        // Three stages: done is green with a check, the current one is blue, the rest are outlined.
        for(int i=0;i<3;i++){
            const auto mark=sharescreen::stageMark(i,stageAt);const int x=stageLeft+i*stageWidth,d=S(18);
            if(mark==sharescreen::Stage::pending){Gdiplus::Pen pen(gp(idle),line);g.DrawEllipse(&pen,x,stageY,d,d);}
            else{Gdiplus::SolidBrush fill(gp(mark==sharescreen::Stage::done?ok:accentColor));g.FillEllipse(&fill,x,stageY,d,d);}
            if(mark==sharescreen::Stage::done){
                Gdiplus::Pen tick(Gdiplus::Color(255,255,255,255),float(S(2)));
                Gdiplus::PointF p[]={{float(x+S(5)),float(stageY+S(9))},{float(x+S(8)),float(stageY+S(12))},{float(x+S(13)),float(stageY+S(6))}};
                g.DrawLines(&tick,p,3);
            }
        }
    }
    SetBkMode(dc,TRANSPARENT);
    auto write=[&](const std::wstring& s,RECT r,COLORREF color,UINT align){SelectObject(dc,font);SetTextColor(dc,color);DrawTextW(dc,s.c_str(),-1,&r,align|DT_SINGLELINE|DT_NOPREFIX|DT_END_ELLIPSIS);};
    const wchar_t* stages[]={stagePair,linkReceiver?stageShare:stageConnect,linkReceiver?stageControlled:stageControl};
    for(int i=0;i<3;i++){
        const auto mark=sharescreen::stageMark(i,stageAt);const int x=stageLeft+i*stageWidth,d=S(18);
        if(mark!=sharescreen::Stage::done)
            write(std::to_wstring(i+1),RECT{x,stageY,x+d,stageY+d},mark==sharescreen::Stage::current?RGB(255,255,255):mutedColor,DT_CENTER|DT_VCENTER);
        write(stages[i],RECT{x+d+S(6),stageY-S(2),x+stageWidth,stageY+d+S(2)},mark==sharescreen::Stage::pending?mutedColor:inkColor,DT_LEFT|DT_VCENTER);
    }
    write(link.label,RECT{lineLeft,lineY-S(30),lineRight,lineY-S(12)},mutedColor,DT_CENTER);
    write(link.hint,RECT{lineLeft,lineY+S(12),lineRight,lineY+S(32)},mutedColor,DT_CENTER);
    const int nameY=iconTop+S(48);
    write(computerName(),RECT{cx1-devices/2,nameY,cx1+devices/2,nameY+S(20)},inkColor,DT_CENTER);
    write(thisComputer,RECT{cx1-devices/2,nameY+S(20),cx1+devices/2,nameY+S(40)},mutedColor,DT_CENTER);
    write(link.peer.empty()?std::wstring(noDevice):link.peer,RECT{cx2-devices/2,nameY,cx2+devices/2,nameY+S(20)},inkColor,DT_CENTER);
    if(link.peer.empty())write(noDeviceHint,RECT{cx2-devices/2,nameY+S(20),cx2+devices/2,nameY+S(40)},mutedColor,DT_CENTER);
}
// Accessible text for the diagram, read by Narrator and other screen readers.
static std::wstring heroText(){
    const wchar_t* stages[]={WorkspaceUI::stagePair,linkReceiver?WorkspaceUI::stageShare:WorkspaceUI::stageConnect,linkReceiver?WorkspaceUI::stageControlled:WorkspaceUI::stageControl};
    std::wstring step=stageAt>=3?L"全部完成":stages[stageAt];
    return L"連線圖："+link.label+L"。"+link.hint+L"。目前步驟："+step;
}
static void updateAnimation(){
    if(setup||!window||!heroView)return;
    BOOL motion=TRUE;SystemParametersInfoW(SPI_GETCLIENTAREAANIMATION,0,&motion,0);
    using sharescreen::Link;
    const bool want=motion&&page==0&&(link.link==Link::waiting||link.link==Link::active)&&visibleBit(window)&&!IsIconic(window);
    if(want==heroAnimating)return;
    heroAnimating=want;
    if(want)SetTimer(window,2,33,nullptr);else KillTimer(window,2);
    InvalidateRect(heroView,nullptr,FALSE);
}
static void paintWorkspace(HDC dc,const RECT& client){
    using namespace WorkspaceUI;
    const int left=S(SIDE)+S(10),right=client.right-S(10);
    const COLORREF side=systemContrast?canvasColor:rgb24(palette->sidebar);
    const float radius=float(S(radiusCard)),line=float(S(1));
    {
        Gdiplus::Graphics g(dc);g.SetSmoothingMode(Gdiplus::SmoothingModeAntiAlias);
        // The sidebar is a filled panel without a border, the same as the Mac.
        roundShape(g,box(S(8),S(8),S(SIDE)-S(4),client.bottom-S(8)),radius,&side,systemContrast?lineColor:side,line);
        auto card=[&](int top,int bottom,bool filled){roundShape(g,box(left,S(top),right,S(bottom)),radius,filled?&panelColor:nullptr,lineColor,line);};
        if(page==3){
            int top,bottom;settingsView(client,top,bottom);
            g.SetClip(Gdiplus::Rect(left,top,right-left,bottom-top));
            for(int i=0;i<layout::settingsCount;++i){
                const int top=settingsTops[i];
                card(top-settingsScroll,top+settingsHeights[i]-settingsScroll,true);
            }
            g.ResetClip();
            // A thin bar on the right shows where the page is scrolled to.
            if(const int most=settingsMax();most>0){
                const int track=bottom-top,thumb=std::max(S(24),MulDiv(track,MulDiv(bottom,96,dpi)-100,SET_END-100));
                const int at=top+MulDiv(track-thumb,settingsScroll,most);
                Gdiplus::SolidBrush bar(gp(mutedColor,140));g.FillRectangle(&bar,right+S(3),at,S(4),thumb);
            }
        }
        if(page==4)card(186,MulDiv(client.bottom,96,dpi)-135,true);
        if(screensEmpty())card(130,292,true);
        // Home cards are filled with the card colour, the same as the Mac and the other pages.
        if(page==0)card(homeCardTop(),homeCardBottom(),true);
        // A well with a line border around every visible text box, cut to the settings view
        // on the settings page so a box scrolled under the header draws nothing there.
        {
            int top=0,bottom=client.bottom;if(page==3)settingsView(client,top,bottom);
            g.SetClip(Gdiplus::Rect(left,top,right-left,bottom-top));
            for(auto& f:fieldFrames){
                if(f.first==out_code||!visibleBit(f.first))continue;
                const RECT r=f.second;
                if(r.bottom<=top||r.top>=bottom)continue;
                roundShape(g,box(r.left,r.top,r.right,r.bottom),float(S(radiusControl)),&fieldColor,systemContrast?inkColor:lineColor,line);
            }
            g.ResetClip();
        }
        // Role switch removed in 0.15; its background well is no longer drawn.
    }
    SetBkMode(dc,TRANSPARENT);SelectObject(dc,font);
    // Sidebar footer: a small monitor icon, then which computer this is.
    RECT name{S(44),client.bottom-S(62),S(SIDE)-S(20),client.bottom-S(42)},role{S(44),client.bottom-S(40),S(SIDE)-S(20),client.bottom-S(20)};
    drawIcon(dc,WorkspaceUI::iconThisPC,S(32),client.bottom-S(52),S(18),inkColor);SelectObject(dc,font);
    // Settings card headings: the Mac's icon in a tinted square, left of each title, cut to the
    // scrolling area like the cards.
    if(page==3){
        int top,bottom;settingsView(client,top,bottom);
        const int saved=SaveDC(dc);IntersectClipRect(dc,left,top,right,bottom);
        const HWND titles[]={sectionTitle,sectionInput,sectionDisplay,sectionFiles,sectionDiag,sectionAbout};
        const wchar_t* glyphs[]={iconGeneral,iconInput,iconDisplay,iconFiles,iconDiagnostics,iconAbout};
        auto tint=CreateSolidBrush(systemContrast?canvasColor:rgb24(palette->accentTint));
        for(int i=0;i<6;++i){
            if(!titles[i]||!IsWindowVisible(titles[i]))continue;
            RECT at{};GetWindowRect(titles[i],&at);MapWindowPoints(nullptr,window,(POINT*)&at,2);
            const int cx=at.left-S(20),cy=(at.top+at.bottom)/2,half=S(13);
            SelectObject(dc,tint);SelectObject(dc,GetStockObject(NULL_PEN));
            RoundRect(dc,cx-half,cy-half,cx+half+1,cy+half+1,S(radiusControl),S(radiusControl));
            drawIcon(dc,glyphs[i],cx,cy,S(16),systemContrast?inkColor:rgb24(palette->accentInk));
        }
        RestoreDC(dc,saved);DeleteObject(tint);SelectObject(dc,font);
    }
    SetTextColor(dc,inkColor);DrawTextW(dc,computerName().c_str(),-1,&name,DT_LEFT|DT_SINGLELINE|DT_NOPREFIX|DT_END_ELLIPSIS);
    SetTextColor(dc,mutedColor);DrawTextW(dc,thisComputer,-1,&role,DT_LEFT|DT_SINGLELINE|DT_NOPREFIX);
    // Role switch removed in 0.15; the hint that sat beside it is no longer drawn.
}
static LRESULT CALLBACK proc(HWND h,UINT msg,WPARAM wp,LPARAM lp){
    // The installer asks a running ShareScreen to exit before it updates the files; the app
    // notes whether it was sharing so the new version can resume, then exits like 結束 ShareScreen.
    static const UINT update_exit=RegisterWindowMessageW(L"ShareScreenUpdateExit");
    if(msg==update_exit&&update_exit&&!setup){call("{\"op\":\"update_exit\"}");DestroyWindow(h);return 0;}
    if(msg==WM_DRAWITEM&&!setup&&wp==95){
        // Paint off screen first so the moving parts do not flicker.
        auto& item=*reinterpret_cast<DRAWITEMSTRUCT*>(lp);const RECT box=item.rcItem;
        HDC mem=CreateCompatibleDC(item.hDC);HBITMAP bmp=CreateCompatibleBitmap(item.hDC,box.right,box.bottom);auto old=SelectObject(mem,bmp);
        paintHero(mem,box);BitBlt(item.hDC,0,0,box.right,box.bottom,mem,0,0,SRCCOPY);
        SelectObject(mem,old);DeleteObject(bmp);DeleteDC(mem);return TRUE;
    }
    if(msg==WM_MEASUREITEM&&!setup&&wp==97){reinterpret_cast<MEASUREITEMSTRUCT*>(lp)->itemHeight=S(40);return TRUE;}
    if(msg==WM_DRAWITEM&&!setup&&wp==97){drawPeerCard(*reinterpret_cast<DRAWITEMSTRUCT*>(lp));return TRUE;}
    if(msg==WM_DRAWITEM&&!setup&&wp==37){preview::paint(*reinterpret_cast<DRAWITEMSTRUCT*>(lp));return TRUE;}
    if(msg==WM_DRAWITEM&&!setup&&drawWorkspaceButton(*reinterpret_cast<DRAWITEMSTRUCT*>(lp)))return TRUE;
    if(msg==WM_CREATE){diagnostic=0;settingsScroll=0;clippedControls.clear();heroAnimating=false;nextReport=0;reportText.clear();pairForm=false;hasPeers=false;canTransfer=false;receive_selected=false;can_send=false;session_busy=false;cancel_role();workspace_live=false;page=0;window=h;link={};stageAt=0;linkReceiver=false;
        if(!setup&&!gdiplusToken){Gdiplus::GdiplusStartupInput input;Gdiplus::GdiplusStartup(&gdiplusToken,&input,nullptr);}HDC dc=GetDC(h);dpi=(UINT)GetDeviceCaps(dc,LOGPIXELSY);ReleaseDC(h,dc);
        update_fonts();
        state_label=control(L"STATIC",L"正在準備…",0,20,16,720,32,0,SS_NOPREFIX);SendMessageW(state_label,WM_SETFONT,(WPARAM)title,TRUE);
        next_label=control(L"STATIC",L"",0,20,52,720,40,0,SS_NOPREFIX);
        if(setup){
            ShowWindow(next_label,SW_HIDE);
            details=control(L"EDIT",L"正在讀取目前安裝狀態…",0,20,56,720,180,0,ES_READONLY|ES_MULTILINE|WS_VSCROLL|WS_TABSTOP);
            notice=control(L"STATIC",L"",0,20,246,720,60,0,SS_NOPREFIX);
            btn_install=control(L"BUTTON",L"安裝／更新",101,20,0,180,36,16,WS_TABSTOP|BS_DEFPUSHBUTTON);
            btn_launch=control(L"BUTTON",L"開啟 ShareScreen",18,210,0,200,36,16,WS_TABSTOP);
            btn_uninstall=control(L"BUTTON",L"解除安裝…",102,470,0,140,36,16,WS_TABSTOP);
            btn_close=control(L"BUTTON",L"關閉",103,620,0,120,36,16,WS_TABSTOP);
            ShowWindow(btn_launch,SW_HIDE);
            refresh();return 0;
        }
        page_title=control(L"STATIC",WorkspaceUI::home,0,20,9,312,32,0,SS_NOPREFIX);SendMessageW(page_title,WM_SETFONT,(WPARAM)title,TRUE);
        SendMessageW(state_label,WM_SETFONT,(WPARAM)font,TRUE);
        badge=control(L"BUTTON",WorkspaceUI::linkNone,54,338,16,90,28,0,WS_TABSTOP);
        heroView=control(L"STATIC",L"",95,0,HERO_TOP,400,HERO_HEIGHT,0,SS_OWNERDRAW|SS_NOPREFIX);
        SetWindowTextW(heroView,heroText().c_str());
        const wchar_t* labels[]={WorkspaceUI::home,WorkspaceUI::displays,WorkspaceUI::devices,WorkspaceUI::settings,WorkspaceUI::diagnostics};
        for(int i=0;i<5;i++)pages[i]=control(L"BUTTON",labels[i],40+i,20+145*i,99,140,WorkspaceUI::tabHeight,0,WS_TABSTOP|BS_OWNERDRAW);
        manualAddress=control(L"BUTTON",WorkspaceUI::manualAddress,53,20,316,340,32,0,WS_TABSTOP);
        const wchar_t* groups[]={nullptr,nullptr,nullptr,nullptr,
            WorkspaceUI::overview,WorkspaceUI::network,WorkspaceUI::debug};
        for(int i=4;i<7;i++)control(L"BUTTON",groups[i],60+i,20,146,100,30,0,WS_TABSTOP|BS_OWNERDRAW);
        sectionDisplay=control(L"STATIC",WorkspaceUI::displayTitle,0,36,205,680,24,0,SS_NOPREFIX);
        sectionNote=control(L"STATIC",L"狀態提示會在螢幕上方短暫顯示狀態；登入後自動開啟需先完成配對。",0,36,250,680,44,0,SS_NOPREFIX);
        displayNote=control(L"STATIC",L"在「螢幕」選擇要分享的桌面或按「設定延伸桌面…」；延伸桌面的畫質在主控端的「設定」調整。",0,36,250,680,44,0,SS_NOPREFIX);
        const wchar_t* metrics[]={WorkspaceUI::rtt,WorkspaceUI::sent,WorkspaceUI::received,WorkspaceUI::painted};
        for(int i=0;i<4;i++){
            control(L"STATIC",metrics[i],87+i,36+170*i,235,163,23,0);
            control(L"STATIC",i?L"— fps":L"— ms",91+i,36+170*i,261,163,30,0);
        }
        diagTitle=control(L"STATIC",L"",0,36,201,300,24,0,SS_NOPREFIX);
        diagNote=control(L"STATIC",L"",0,36,231,660,22,0,SS_NOPREFIX);
        control(L"BUTTON",WorkspaceUI::inspectDebug,68,352,194,172,30,0,WS_TABSTOP);
        control(L"BUTTON",WorkspaceUI::copyReport,67,540,194,180,30,0,WS_TABSTOP);
        sectionTitle=control(L"STATIC",WorkspaceUI::generalTitle,0,20,145,720,24,0,SS_NOPREFIX);
        sectionInput=control(L"STATIC",WorkspaceUI::inputTitle,0,20,211,720,24,0,SS_NOPREFIX);
        sectionFiles=control(L"STATIC",WorkspaceUI::filesTitle,0,20,363,720,24,0,SS_NOPREFIX);
        for(HWND c:{sectionTitle,sectionInput,sectionFiles,sectionDisplay,diagTitle,sectionDiag,sectionAbout})SendMessageW(c,WM_SETFONT,(WPARAM)head,TRUE);
        control(L"BUTTON",L"配對其他裝置…",49,500,372,240,32,0,WS_TABSTOP);
        roles[0]=control(L"BUTTON",WorkspaceUI::controller,45,20,146,354,WorkspaceUI::cardHeight,0,WS_TABSTOP|BS_OWNERDRAW);
        roles[1]=control(L"BUTTON",WorkspaceUI::receiver,46,386,146,354,WorkspaceUI::cardHeight,0,WS_TABSTOP|BS_OWNERDRAW);
        home_pair=control(L"BUTTON",WorkspaceUI::showCode,47,20,402,246,30,0,WS_TABSTOP);
        detail_button=control(L"BUTTON",WorkspaceUI::details,48,564,13,176,34,0,WS_TABSTOP);
        screen_hint=control(L"STATIC",WorkspaceUI::arrangeTitle,0,20,147,720,26,0,SS_NOPREFIX);
        SendMessageW(screen_hint,WM_SETFONT,(WPARAM)head,TRUE);
        home_help=control(L"STATIC",L"主控其他電腦：輸入對方位址。首次配對請先在對方按「顯示配對碼」。",0,20,174,720,26,0,SS_NOPREFIX);
        control(L"BUTTON",WorkspaceUI::windowsMode,34,20,178,225,32,0,WS_TABSTOP|BS_OWNERDRAW);
        control(L"BUTTON",WorkspaceUI::macMode,35,255,178,225,32,0,WS_TABSTOP|BS_OWNERDRAW);
        control(L"STATIC",L"螢幕排列預覽",37,20,220,218,44,0,SS_OWNERDRAW|SS_NOPREFIX);
        control(L"BUTTON",L"分享本機畫面…",38,248,220,252,32,0,WS_TABSTOP|BS_OWNERDRAW);
        control(L"BUTTON",L"設定延伸桌面…",39,510,220,230,32,0,WS_TABSTOP);
        screens_empty=control(L"STATIC",WorkspaceUI::screensEmptyBody,0,36,186,680,44,0,SS_NOPREFIX);
        control(L"BUTTON",WorkspaceUI::goHomeConnect,57,36,240,180,32,0,WS_TABSTOP);
        screen_info=control(L"EDIT",L"",0,20,220,720,190,0,ES_READONLY|ES_MULTILINE|WS_VSCROLL|WS_TABSTOP);
        clipboard_note=control(L"STATIC",L"主控端開啟共用剪貼簿後，文字與 PNG 圖片（最多 4 MiB）都會同步。",0,20,390,720,26,0,SS_NOPREFIX);
        check_update=control(L"BUTTON",WorkspaceUI::checkUpdates,33,565,170,175,34,0,WS_TABSTOP);
        // 設定頁的「診斷」卡與「安裝與版本」卡（0.15：把螢幕頁的診斷資訊與版本收進設定頁，貼近 Mac 版面）。
        sectionDiag=control(L"STATIC",L"診斷",0,36,201,680,24,0,SS_NOPREFIX);
        diag_summary=control(L"EDIT",L"",0,36,235,680,92,0,ES_READONLY|ES_MULTILINE|WS_VSCROLL|WS_TABSTOP);
        subclass(diag_summary,passTabProc);
        control(L"BUTTON",L"開啟完整診斷…",55,36,331,230,32,0,WS_TABSTOP);
        sectionAbout=control(L"STATIC",L"安裝與版本",0,36,201,680,24,0,SS_NOPREFIX);
        about_version=control(L"STATIC",L"",0,36,235,460,24,0,SS_NOPREFIX);
        for(int i=0;i<layout::settingsCount;++i)
            if(layout::settingsCollapsible[i])control(L"BUTTON",L"",150+i,0,0,10,10,0,WS_TABSTOP);
        sharescreen::inputOptions.store(readInputOptions());
        control(L"BUTTON",WorkspaceUI::slow,76,112,235,75,29,0,WS_TABSTOP);
        control(L"BUTTON",WorkspaceUI::standard,77,196,235,75,29,0,WS_TABSTOP);
        control(L"BUTTON",WorkspaceUI::fast,78,280,235,75,29,0,WS_TABSTOP);
        control(L"BUTTON",WorkspaceUI::resetSpeed,79,545,235,175,29,0,WS_TABSTOP);
        control(L"STATIC",WorkspaceUI::speed,86,36,239,74,24,0);
        for(int i=0;i<2;i++){
            control(L"STATIC",i?WorkspaceUI::scroll:WorkspaceUI::pointer,82+i,36,272+65*i,220,23,0);
            control(L"STATIC",L"",84+i,600,272+65*i,120,23,0,SS_RIGHT);
            auto bar=control(TRACKBAR_CLASSW,i?WorkspaceUI::scroll:WorkspaceUI::pointer,80+i,36,296+65*i,684,34,0,WS_TABSTOP|TBS_NOTICKS);
            SendMessageW(bar,TBM_SETRANGE,TRUE,MAKELONG(i?WorkspaceUI::scrollMin:WorkspaceUI::pointerMin,i?WorkspaceUI::scrollMax:WorkspaceUI::pointerMax));
        }
        DWORD gains=0,bytesGain=sizeof(gains);
        RegGetValueW(HKEY_CURRENT_USER,optionsPath,L"ControllerGain",RRF_RT_REG_DWORD,nullptr,&gains,&bytesGain);
        speedSettings(h,gains&255,gains>>8,false);
        const wchar_t* inputLabels[]={WorkspaceUI::acceleration,WorkspaceUI::reverseScroll,L"交換 Ctrl 與 Win（Mac ⌘）"};
        for(int i=0;i<3;i++){
            auto item=control(L"BUTTON",inputLabels[i],50+i,20+206*i,242,i==2?308:202,30,0,WS_TABSTOP|BS_AUTOCHECKBOX);
            SendMessageW(item,BM_SETCHECK,(sharescreen::inputOptions.load()&(1u<<i))?BST_CHECKED:BST_UNCHECKED,0);
        }
        settings_help=control(L"STATIC",L"游標速度套用於 F8 跨屏。控制視窗使用絕對位置，Esc 暫停。\r\n控制 Mac 時，單按 Shift 或 Caps Lock 切換 ABC／注音。",0,20,282,720,56,0,SS_NOPREFIX);
        transfer_state=control(L"STATIC",L"",0,20,416,720,42,0,SS_NOPREFIX);
        // 主要動作
        btn_start=control(L"BUTTON",WorkspaceUI::resumeStandby,1,20,137,180,30,0,WS_TABSTOP|BS_OWNERDRAW);
        btn_stop=control(L"BUTTON",WorkspaceUI::stopSharing,2,210,137,250,30,0,WS_TABSTOP);
        btn_refresh=control(L"BUTTON",WorkspaceUI::refresh,3,620,137,120,30,0,WS_TABSTOP);
        // 配對：平常只有一行摘要與一個按鈕；配對進行中才展開下方區塊（y204–330）
        pair_title=control(L"STATIC",L"配對",0,20,171,200,22,0,SS_NOPREFIX);SendMessageW(pair_title,WM_SETFONT,(WPARAM)head,TRUE);
        summary_label=control(L"STATIC",L"",0,20,194,510,22,0,SS_NOPREFIX);
        btn_pair_show=control(L"BUTTON",WorkspaceUI::showCode,12,540,175,200,34,0,WS_TABSTOP);
        // 任一台都能顯示或輸入配對碼；輸入表單沿用首頁「控制其他電腦」的欄位，與 Mac 相同。
        btn_pair_enter=control(L"BUTTON",WorkspaceUI::enterCode,17,540,215,200,34,0,WS_TABSTOP);
        pair_code_edit=control(L"EDIT",L"",0,20,206,230,58,0,ES_READONLY|ES_MULTILINE|ES_CENTER);quick_controls.push_back(pair_code_edit);
        pair_status_label=control(L"STATIC",L"",0,264,210,476,22,0,SS_NOPREFIX);quick_controls.push_back(pair_status_label);
        pair_detail_label=control(L"STATIC",L"",0,264,236,476,22,0,SS_NOPREFIX);quick_controls.push_back(pair_detail_label);
        pair_peer_label=control(L"STATIC",L"目前沒有等待核准的裝置",0,20,272,720,22,0,SS_NOPREFIX);quick_controls.push_back(pair_peer_label);
        pair_allow=control(L"BUTTON",WorkspaceUI::allowDevice,14,20,298,170,34,0,WS_TABSTOP);quick_controls.push_back(pair_allow);
        pair_deny=control(L"BUTTON",WorkspaceUI::denyDevice,15,200,298,110,34,0,WS_TABSTOP);quick_controls.push_back(pair_deny);
        btn_pair_cancel=control(L"BUTTON",WorkspaceUI::cancelPairing,13,610,298,130,34,0,WS_TABSTOP);quick_controls.push_back(btn_pair_cancel);
        out_controls.push_back(control(L"STATIC",WorkspaceUI::peerAddress,0,20,215,155,26,0));
        out_ip=control(L"EDIT",L"",0,180,210,300,32,0,WS_TABSTOP|ES_AUTOHSCROLL);out_controls.push_back(out_ip);SendMessageW(out_ip,EM_SETLIMITTEXT,15,0);subclass(out_ip,cueProc);
        out_controls.push_back(control(L"STATIC",WorkspaceUI::sixDigitCode,0,20,259,155,26,0));
        out_code=control(L"EDIT",L"",0,180,254,300,32,0,WS_TABSTOP|ES_NUMBER);out_controls.push_back(out_code);SendMessageW(out_code,EM_SETLIMITTEXT,6,0);
        subclass(out_code,codeSlotsProc);
        out_controls.push_back(control(L"BUTTON",WorkspaceUI::pairDevice,26,500,254,240,32,0,WS_TABSTOP));
        out_controls.push_back(control(L"STATIC",WorkspaceUI::pairedDevices,0,20,306,155,26,0));
        // 已配對裝置以一列卡片呈現（一張佔滿、兩張各半，更多時左右捲動）；選取的卡片是連線對象。
        out_peer=control(L"LISTBOX",L"",97,180,301,300,40,0,LBS_OWNERDRAWFIXED|LBS_HASSTRINGS|LBS_NOTIFY|LBS_NOINTEGRALHEIGHT|LBS_MULTICOLUMN|WS_TABSTOP|WS_HSCROLL);out_controls.push_back(out_peer);
        out_controls.push_back(control(L"BUTTON",WorkspaceUI::connectDevice,27,500,298,240,34,0,WS_TABSTOP|BS_OWNERDRAW));
        out_info=control(L"STATIC",L"",0,20,352,720,46,0,SS_NOPREFIX);out_controls.push_back(out_info);
        // 已配對的裝置與移除（配對區塊收合時顯示）
        peers=control(L"COMBOBOX",L"",0,20,402,380,200,0,CBS_DROPDOWNLIST|WS_VSCROLL|WS_TABSTOP);
        btn_revoke=control(L"BUTTON",L"移除所選裝置",10,410,400,190,30,0,WS_TABSTOP);
        // 摺疊開關列與診斷面板：排在區塊下方，區塊收合時整組上移
        diag_edit=control(L"EDIT",L"",0,20,185,720,66,0,ES_READONLY|ES_MULTILINE|WS_VSCROLL|WS_TABSTOP);subclass(diag_edit,passTabProc);placements.back().zone=1;ShowWindow(diag_edit,SW_HIDE);
        // 底部資訊與控制（對齊視窗底緣，永不被版面擠出）
        notice=control(L"STATIC",L"",0,20,0,720,44,76,SS_NOPREFIX);
        hint_label=control(L"STATIC",L"關閉視窗會縮小到通知區，共享不會中斷。",0,20,0,720,20,52,SS_NOPREFIX);
        startup=control(L"BUTTON",WorkspaceUI::loginLaunch,4,20,0,304,26,16,BS_AUTOCHECKBOX|WS_TABSTOP);
        status_hud=control(L"BUTTON",WorkspaceUI::statusHints,98,36,0,460,26,0,BS_AUTOCHECKBOX|WS_TABSTOP);
        // Tab order follows the Mac: 狀態提示, then 登入後自動開啟.
        SetWindowPos(startup,status_hud,0,0,0,0,SWP_NOMOVE|SWP_NOSIZE|SWP_NOACTIVATE);
        SendMessageW(status_hud,BM_SETCHECK,sharescreen::hud::enabled()?BST_CHECKED:BST_UNCHECKED,0);
        // Files move by copy and paste (0.15). Save and skip appear only for a file that an
        // older Mac sent with its send button.
        control(L"BUTTON",L"另存檔案",31,330,0,110,32,12,WS_TABSTOP);
        control(L"BUTTON",L"略過",32,448,0,110,32,12,WS_TABSTOP);
        control(L"BUTTON",WorkspaceUI::quitApp,11,570,0,170,32,12,WS_TABSTOP);
        applyPalette(h);
        CoInitializeEx(nullptr,COINIT_APARTMENTTHREADED);accSetup();
        settingsTabOrder();
        apply_view();tray_add();refreshEvery=0;noticeWindow=h;refresh();return 0;
    }
    if(msg==WM_SETTINGCHANGE&&!setup&&canvasBrush){applyPalette(h);refresh();return 0;}
    if(msg==WM_ERASEBKGND&&!setup&&canvasBrush){RECT r;GetClientRect(h,&r);FillRect((HDC)wp,&r,canvasBrush);return TRUE;}
    if(!setup&&canvasBrush&&(msg==WM_CTLCOLORSTATIC||msg==WM_CTLCOLOREDIT||msg==WM_CTLCOLORLISTBOX||msg==WM_CTLCOLORBTN)){
        HDC dc=(HDC)wp;HWND c=(HWND)lp;
        RECT box;GetWindowRect(c,&box);MapWindowPoints(nullptr,h,(POINT*)&box,2);
        RECT bounds;GetClientRect(h,&bounds);
        bool card=page==3?isSetting(c):page==4?box.top>=S(187)&&box.top<bounds.bottom-S(122):inHomeCard(c);
        if(screensEmpty()&&(c==screen_hint||c==screens_empty))card=true;
        if(msg==WM_CTLCOLORLISTBOX||c==screen_info)card=true;
        // Text boxes are wells, the same as the Mac's fields: the well colour, with a line
        // border that paintWorkspace draws around them.
        if(msg==WM_CTLCOLOREDIT||(msg==WM_CTLCOLORSTATIC&&isEdit(c))){
            SetBkColor(dc,fieldColor);SetTextColor(dc,IsWindowEnabled(c)?inkColor:mutedColor);return (LRESULT)fieldBrush;
        }
        SetBkColor(dc,card?panelColor:canvasColor);
        SetTextColor(dc,c==state_label?state_colour:(!IsWindowEnabled(c)||c==hint_label||c==pair_detail_label||c==next_label||c==sectionNote||c==displayNote||c==settings_help||c==screens_empty?mutedColor:inkColor));
        return (LRESULT)(card?panelBrush:canvasBrush);
    }
    if((msg==WM_PAINT||msg==WM_PRINTCLIENT)&&!setup&&canvasBrush){
        PAINTSTRUCT ps{};HDC dc=msg==WM_PAINT?BeginPaint(h,&ps):(HDC)wp;
        RECT client{};GetClientRect(h,&client);
        if(msg==WM_PRINTCLIENT)FillRect(dc,&client,canvasBrush);
        paintWorkspace(dc,client);
        if(msg==WM_PAINT)EndPaint(h,&ps);return 0;
    }
    if(msg==WM_SIZE){if(wp!=SIZE_MINIMIZED)relayout();DefWindowProcW(h,msg,wp,lp);return 0;}
    if(msg==WM_DPICHANGED){UINT nd=HIWORD(wp);if(nd){dpi=nd;update_fonts();relayout();if(lp){auto rect=(RECT*)lp;SetWindowPos(h,nullptr,rect->left,rect->top,rect->right-rect->left,rect->bottom-rect->top,SWP_NOZORDER|SWP_NOACTIVATE);}}return 0;}
    if(msg==WM_TIMER&&wp==2){InvalidateRect(heroView,nullptr,FALSE);return 0;}
    if(msg==WM_TIMER||msg==WM_STATE_CHANGED){
        if(msg==WM_STATE_CHANGED)stateNotice.handled();
        refresh();updateAccessibility();updateAnimation();
        return 0;
    }
    if(msg==WM_APP+1){if(lp==WM_LBUTTONDBLCLK||lp==WM_LBUTTONUP){ShowWindow(h,SW_RESTORE);SetForegroundWindow(h);}if(lp==WM_RBUTTONUP){POINT p;GetCursorPos(&p);auto menu=CreatePopupMenu();AppendMenuW(menu,MF_STRING,20,L"開啟 ShareScreen");AppendMenuW(menu,MF_STRING,2,L"停止並釋放輸入");AppendMenuW(menu,MF_STRING,11,WorkspaceUI::quitApp);SetForegroundWindow(h);int selected=TrackPopupMenu(menu,TPM_RETURNCMD|TPM_NONOTIFY,p.x,p.y,0,h,nullptr);DestroyMenu(menu);if(selected==20){ShowWindow(h,SW_RESTORE);SetForegroundWindow(h);}else if(selected)SendMessageW(h,WM_COMMAND,selected,0);}return 0;}
    if(msg==WM_APP+2){ // 背景安裝／解除安裝／開啟完成（或失敗）；指標由此唯一接收點釋放
        auto* p=(Pending*)lp;std::string reply=p?p->result:std::string();delete p;
        op_active=false;restore_setup_buttons();result(reply);refresh();
        if(flag(reply,"close"))DestroyWindow(h);
        return 0;
    }
    if(msg==WM_COMMAND){int id=LOWORD(wp);if(HIWORD(wp)!=BN_CLICKED&&id!=11&&id!=2)return 0;
        if(!setup&&id>=64&&id<=66){
            diagnostic=id-64;
            nextReport=0;apply_view();refresh(true);return 0;
        }
        if(!setup&&id>=76&&id<=79&&page==3){
            using namespace WorkspaceUI;
            speedSettings(h,id==76?pointerSlow:id==78?pointerFast:pointerStandard,id==76?scrollSlow:id==78?scrollFast:scrollStandard,true);
            return 0;
        }
        if(!setup&&id==68&&page==4){
            if(diagnostic==0)diagnostic=2;
            nextReport=0;apply_view();refresh(true);return 0;
        }
        if(!setup&&id==67&&page==4&&diagnostic==2&&!reportText.empty()){
            set(notice,copy(reportText)?"已複製診斷摘要。":"剪貼簿忙碌，請重試。");return 0;
        }
        if(!setup&&id>=50&&id<=52){
            DWORD flags=0;
            for(int i=0;i<3;i++)if(SendDlgItemMessageW(h,50+i,BM_GETCHECK,0,0)==BST_CHECKED)flags|=1u<<i;
            sharescreen::inputOptions.store(flags);
            if(RegSetKeyValueW(HKEY_CURRENT_USER,optionsPath,L"ControllerOptions",REG_DWORD,&flags,sizeof(flags))!=ERROR_SUCCESS)
                set(notice,"無法儲存設定，僅本次有效。");
            return 0;
        }
        if(!setup&&(id==45||id==46)){
            if(!session_busy){receive_selected=id==46;apply_view();refresh();}
            return 0;
        }
        if(!setup&&id==53&&!session_busy){
            manual=!manual;
            if(!manual)SetWindowTextW(out_ip,L"");
            apply_view();refresh();SetFocus(manual?out_ip:manualAddress);return 0;
        }
        if(!setup&&id>=150&&id<150+layout::settingsCount){
            const int section=id-150;settingsOpen[section]=!settingsOpen[section];settingsColumnNow();
            settingsScroll=std::clamp(settingsScroll,0,settingsMax());
            // Tab order follows the new positions (2026-12-31 Windows run: 開啟完整診斷… came
            // after the next card's title), and an opened card scrolls into view.
            settingsTabOrder();
            apply_view();InvalidateRect(GetDlgItem(h,id),nullptr,FALSE);
            if(settingsOpen[section])revealCard(section);
            return 0;
        }
        if(!setup&&id==49){pairForm=!pairForm;if(!manual&&!pairForm)SetWindowTextW(out_ip,L"");if(!pairForm)SetWindowTextW(out_code,L"");apply_view();refresh();return 0;}
        if(!setup&&id==47){page=2;apply_view();result(call(R"({"op":"pair_start"})"));refresh();return 0;}
        if(!setup&&(id==48||id==54||id==55)){diagnostic=0;nextReport=0;page=4;apply_view();refresh(true);return 0;}
        if(!setup&&id==57){SendMessageW(h,WM_COMMAND,40,0);return 0;}
        if(!setup&&id==39){
            if(MessageBoxW(window,L"已安裝虛擬顯示器或已接上第二台螢幕時，請在 Windows 顯示設定選擇「延伸」。開啟顯示設定？",L"設定延伸桌面",MB_OKCANCEL)==IDOK)
                ShellExecuteW(window,L"open",L"ms-settings:display",nullptr,nullptr,SW_SHOWNORMAL);
            return 0;
        }
        if(!setup&&id==38){
            if(flag(call(R"({"op":"status"})"),"sending")){result(call(R"({"op":"stop_screen"})"));return 0;}
            auto list=call(R"({"op":"sources"})");
            if(!field(list,"error").empty()){result(list);return 0;}
            HMENU menu=CreatePopupMenu();
            for(int i=0;;i++){
                auto label=field(list,("label"+std::to_string(i)).c_str());if(label.empty())break;
                AppendMenuW(menu,MF_STRING,i+1,wide(label).c_str());
            }
            POINT pt;GetCursorPos(&pt);
            int index=TrackPopupMenu(menu,TPM_RETURNCMD,pt.x,pt.y,0,window,nullptr)-1;DestroyMenu(menu);
            if(index>=0){
                auto key=std::to_string(index);
                auto prompt=wide("將此螢幕的所有可見內容分享給已連線的接收端？\n\n"+field(list,("label"+key).c_str()));
                if(MessageBoxW(window,prompt.c_str(),L"確認分享",MB_OKCANCEL|MB_DEFBUTTON2)==IDOK)
                    result(call("{\"op\":\"share_screen\",\"peer\":"+quote(field(list,"peer"))+",\"source\":"+quote(field(list,("source"+key).c_str()))+"}"));
            }
            return 0;
        }
        if(!setup&&(id==34||id==35)){
            result(call("{\"op\":\"workspace\",\"action\":"+std::to_string(id-33)+",\"token\":"+quote(workspace_token)+"}"));
            return 0;
        }
        if(!setup&&id==33){
            ShellExecuteW(h,L"open",L"https://github.com/guan4tou2/ShareScreen/releases",nullptr,nullptr,SW_SHOWNORMAL);
            return 0;
        }
        if(!setup&&id>=40&&id<45){if(page!=id-40)settingsScroll=0;page=id-40;nextReport=0;apply_view();refresh(true);return 0;}
        if(!setup&&id==1){
            change_role("{\"op\":\"start\"}");
            startNotice=true;
        }else if(id==2){cancel_role();startNotice=false;result(call("{\"op\":\"stop\"}"));}else if(id==3)refresh();
        else if(id==32)result(call("{\"op\":\"file_skip\""+transfer_token+"}"));
        else if(id==31){
            auto token=transfer_token;
            auto dst=choose(true,true);
            if(!dst.empty())result(call("{\"op\":\"file_save\",\"path\":"+quote(utf8(dst))+token+"}"));
        }

        else if(id==98){const bool on=SendMessageW(status_hud,BM_GETCHECK,0,0)==BST_CHECKED;
            if(!sharescreen::hud::setEnabled(on)){SendMessageW(status_hud,BM_SETCHECK,on?BST_UNCHECKED:BST_CHECKED,0);set(notice,"無法儲存狀態提示設定");}}
        else if(id==4)result(call(std::string("{\"op\":\"startup\",\"enabled\":")+(SendMessageW(startup,BM_GETCHECK,0,0)==BST_CHECKED?"true}":"false}")));
        else if(id==10){int selected=(int)SendMessageW(peers,CB_GETCURSEL,0,0);if(selected>=0&&selected<(int)peer_fps.size()){
            if(MessageBoxW(h,L"移除所選裝置？\n\n這台電腦會立即停止信任它；若它正在連線，連線會中斷。之後需要重新配對才能連線。",L"ShareScreen",MB_YESNO|MB_ICONWARNING|MB_DEFBUTTON2)!=IDYES)return 0;
            result(call("{\"op\":\"revoke\",\"fingerprint\":"+quote(peer_fps[(size_t)selected])+"}"));refresh();}}
        else if(id==12)result(call("{\"op\":\"pair_start\"}"));
        else if(id==17){if(session_busy||workspace_live)return 0;settingsScroll=0;page=0;nextReport=0;receive_selected=false;pairForm=hasPeers;apply_view();refresh(true);SetFocus(out_code);}
        else if(id==13)result(call("{\"op\":\"pair_cancel\"}"));
        else if(id==14||id==15){if(shown_request.empty())return 0; // 只核准畫面上正在顯示的要求權杖，避免舊點擊核准較新的要求
            result(call(std::string(id==14?"{\"op\":\"pair_approve\"":"{\"op\":\"pair_reject\"")+",\"request_id\":"+quote(shown_request)+"}"));refresh();}
        else if(id==26||id==27){
            int index=(int)SendMessageW(out_peer,LB_GETCURSEL,0,0);
            std::string fp=index>=0&&index<(int)peer_fps.size()?peer_fps[index]:"";
            auto ip=quote(IsWindowVisible(out_ip)?utf8(text(out_ip)):"");
            if(id==26){
                auto reply=call("{\"op\":\"out_pair\",\"ip\":"+ip+",\"code\":"+quote(utf8(text(out_code)))+"}");
                result(reply);SetWindowTextW(out_code,L"");
                // A wrong code clears the box and puts the cursor back in it, as on the Mac.
                if(!field(reply,"error").empty())SetFocus(out_code);
            }
            else {
                auto valid=call("{\"op\":\"check_target\",\"ip\":"+ip+",\"peer\":"+quote(fp)+"}");
                if(!field(valid,"error").empty())result(valid);
                else change_role("{\"op\":\"out_connect\",\"ip\":"+ip+",\"peer\":"+quote(fp)+"}");
            }
            refresh();
        }
        else if(id==18)result(call("{\"op\":\"launch\"}"));
        else if(id==11){if(!setup)call("{\"op\":\"stop\"}");DestroyWindow(h);}
        else if(id==101)begin_op("{\"op\":\"install\"}");
        else if(id==102){if(MessageBoxW(h,L"確定要解除安裝 ShareScreen？\n\n會移除：程式檔案與解除安裝登記。\n會保留：配對資料、憑證與其他你加入的檔案。",L"解除安裝確認",MB_YESNO|MB_ICONWARNING|MB_DEFBUTTON2)==IDYES)begin_op("{\"op\":\"uninstall\"}");}
        else if(id==103){if(op_active){set(notice,"動作仍在執行，無法關閉；請等待完成或失敗訊息。");return 0;}DestroyWindow(h);}
        return 0;
    }
    if(msg==WM_CLOSE){
        cancel_role();
        if(setup){if(op_active){set(notice,"動作仍在執行，無法關閉；請等待完成或失敗訊息。");return 0;}DestroyWindow(h);return 0;}
        if(!tray_hint){tray_hint=true;tray.uFlags|=NIF_INFO;wcscpy_s(tray.szInfo,L"ShareScreen 已縮小到通知區，共享與配對持續運作。要完全離開，請選「結束 ShareScreen」。");wcscpy_s(tray.szInfoTitle,L"ShareScreen");tray.dwInfoFlags=NIIF_INFO;Shell_NotifyIconW(NIM_MODIFY,&tray);}
        ShowWindow(h,SW_HIDE);return 0;
    }
    // Settings check boxes draw as the Mac's switches: the label, then a track that is accent
    // when on and the line colour when off, with a round knob. Windows keeps the check state,
    // the keyboard handling and the check box role for screen readers.
    if(!setup&&!systemContrast&&msg==WM_NOTIFY&&lp&&isSwitch(int(wp))){
        auto draw=reinterpret_cast<NMCUSTOMDRAW*>(lp);
        if(draw->hdr.code==NM_CUSTOMDRAW&&draw->dwDrawStage==CDDS_PREPAINT){
            drawSwitch(*draw);return CDRF_SKIPDEFAULT;
        }
    }
    if(!setup&&!systemContrast&&msg==WM_NOTIFY&&lp&&(wp==80||wp==81)){
        auto draw=reinterpret_cast<NMCUSTOMDRAW*>(lp);
        if(draw->hdr.code==NM_CUSTOMDRAW){
            if(draw->dwDrawStage==CDDS_PREPAINT)return CDRF_NOTIFYITEMDRAW|CDRF_NOTIFYPOSTPAINT;
            // The trackbar's own focus mark is a dotted inverted frame; cover it and draw the
            // app's focus ring instead (2026-12-31 Windows run of b39562c).
            if(draw->dwDrawStage==CDDS_POSTPAINT){
                if(GetFocus()==draw->hdr.hwndFrom){
                    RECT r{};GetClientRect(draw->hdr.hwndFrom,&r);
                    FrameRect(draw->hdc,&r,panelBrush);
                    drawFocusRing(draw->hdc,r,S(WorkspaceUI::radiusControl*2),systemContrast);
                }
                return CDRF_DODEFAULT;
            }
            if(draw->dwDrawStage==CDDS_ITEMPREPAINT){
                auto dc=draw->hdc;
                auto rect=draw->rc;
                if(draw->dwItemSpec==TBCD_CHANNEL){
                    RECT thumb{};
                    SendMessageW(draw->hdr.hwndFrom,TBM_GETTHUMBRECT,0,(LPARAM)&thumb);
                    int mid=(rect.top+rect.bottom)/2;
                    rect.top=mid-S(2);rect.bottom=mid+S(2);
                    auto segment=rect;
                    segment.right=(thumb.left+thumb.right)/2;
                    auto base=CreateSolidBrush(lineColor),filled=CreateSolidBrush(accentColor);
                    FillRect(dc,&rect,base);FillRect(dc,&segment,filled);
                    DeleteObject(base);DeleteObject(filled);
                    return CDRF_SKIPDEFAULT;
                }
                if(draw->dwItemSpec==TBCD_THUMB){
                    int x=(rect.left+rect.right)/2,y=(rect.top+rect.bottom)/2;
                    int saved=SaveDC(dc);
                    auto brush=CreateSolidBrush(darkUI?inkColor:accentColor);
                    SelectObject(dc,brush);SelectObject(dc,GetStockObject(NULL_PEN));
                    Ellipse(dc,x-S(7),y-S(7),x+S(7),y+S(7));
                    RestoreDC(dc,saved);DeleteObject(brush);
                    return CDRF_SKIPDEFAULT;
                }
            }
        }
    }
    if(!setup&&msg==WM_HSCROLL&&lp&&page==3){
        speedSettings(h,SendDlgItemMessageW(h,80,TBM_GETPOS,0,0),SendDlgItemMessageW(h,81,TBM_GETPOS,0,0),true);
        return 0;
    }
    if(msg==WM_GETMINMAXINFO){auto info=(MINMAXINFO*)lp;info->ptMinTrackSize=setup?POINT{S(700),S(420)}:POINT{S(776+SIDE),S(800)};return 0;}
    if(msg==WM_DESTROY){sharescreen::hud::destroy();sharescreen::pastepanel::destroy();noticeWindow=nullptr;if(canvasBrush)DeleteObject(canvasBrush);if(panelBrush)DeleteObject(panelBrush);if(sideBrush)DeleteObject(sideBrush);canvasBrush=panelBrush=sideBrush=nullptr;if(accProps){accProps->Release();accProps=nullptr;}KillTimer(h,1);if(!setup)Shell_NotifyIconW(NIM_DELETE,&tray);if(font)DeleteObject(font);if(head)DeleteObject(head);if(big)DeleteObject(big);if(title)DeleteObject(title);PostQuitMessage(0);return 0;}
    return DefWindowProcW(h,msg,wp,lp);
}
extern "C" int ss_manager_show(Action a,Free f,int is_setup,int hidden){rpc.action=a;rpc.release=f;setup=is_setup!=0;quiet=hidden!=0;diag=false;tray_hint=false;op_active=false;pairing_open=false;state_colour=inkColor;announced_request.clear();tray_state.clear();tray={};enable_visual_styles();placements.clear();quick_controls.clear();peer_fps.clear();last_trusted.clear();const wchar_t* cls=setup?L"ShareScreenSetup":L"ShareScreenManager";if(HWND old=FindWindowW(cls,nullptr)){ShowWindow(old,SW_RESTORE);SetForegroundWindow(old);return 0;}WNDCLASSW c={};c.lpfnWndProc=proc;c.hInstance=GetModuleHandleW(nullptr);c.lpszClassName=cls;c.hCursor=LoadCursorW(nullptr,IDC_ARROW);c.hIcon=app_icon(SM_CXICON,SM_CYICON);c.hbrBackground=(HBRUSH)(COLOR_WINDOW+1);RegisterClassW(&c);
    DWORD style=WS_OVERLAPPEDWINDOW|WS_CLIPCHILDREN;RECT rc={0,0,setup?760:760+SIDE,setup?470:780};AdjustWindowRectEx(&rc,style,FALSE,0);
    font=nullptr;head=nullptr;big=nullptr;title=nullptr;
    HWND h=CreateWindowW(cls,setup?L"ShareScreen 安裝程式":WorkspaceUI::workspaceTitle,style,CW_USEDEFAULT,CW_USEDEFAULT,rc.right-rc.left,rc.bottom-rc.top,nullptr,nullptr,c.hInstance,nullptr);if(!h)return 1;SendMessageW(h,WM_SETICON,ICON_SMALL,(LPARAM)app_icon(SM_CXSMICON,SM_CYSMICON));
    RECT wr{};GetWindowRect(h,&wr);MONITORINFO mi={};mi.cbSize=sizeof(mi);if(GetMonitorInfoW(MonitorFromWindow(h,MONITOR_DEFAULTTONEAREST),&mi)){ // 初始位置收斂在有效工作區內
        int w=std::min(wr.right-wr.left,mi.rcWork.right-mi.rcWork.left),ht=std::min(wr.bottom-wr.top,mi.rcWork.bottom-mi.rcWork.top);
        int x=std::max(mi.rcWork.left,std::min(wr.left,mi.rcWork.right-w)),y=std::max(mi.rcWork.top,std::min(wr.top,mi.rcWork.bottom-ht));
        SetWindowPos(h,nullptr,x,y,w,ht,SWP_NOZORDER|SWP_NOACTIVATE);
    }
    ShowWindow(h,quiet?SW_HIDE:SW_SHOW);MSG msg;
    while(GetMessageW(&msg,nullptr,0,0)>0){
        // Ctrl+1..3 open the sidebar tabs, as Command+1..3 do on the Mac.
        if(!setup&&msg.message==WM_KEYDOWN&&msg.wParam>='1'&&msg.wParam<='3'&&(GetKeyState(VK_CONTROL)&0x8000)&&!(GetKeyState(VK_MENU)&0x8000)){
            static constexpr int tabs[]={40,41,43};
            SendMessageW(h,WM_COMMAND,MAKEWPARAM(tabs[msg.wParam-'1'],BN_CLICKED),0);continue;
        }
        // Settings scrolls with the wheel and Page Up/Page Down, like the Mac settings page.
        if(!setup&&page==3&&msg.message==WM_MOUSEWHEEL&&(msg.hwnd==h||IsChild(h,msg.hwnd))){
            scrollSettings(settingsScroll-GET_WHEEL_DELTA_WPARAM(msg.wParam)*48/WHEEL_DELTA);continue;
        }
        if(!setup&&page==3&&msg.message==WM_KEYDOWN&&(msg.wParam==VK_NEXT||msg.wParam==VK_PRIOR)){
            scrollSettings(settingsScroll+(msg.wParam==VK_NEXT?300:-300));continue;
        }
        if(!IsDialogMessageW(h,&msg)){TranslateMessage(&msg);DispatchMessageW(&msg);}
        if(!setup&&page==3){HWND focus=GetFocus();if(focus!=lastFocus){lastFocus=focus;revealSetting(focus);}}
    }
    if(gdiplusToken){Gdiplus::GdiplusShutdown(gdiplusToken);gdiplusToken=0;}
    return 0;}
extern "C" int ss_startup(const wchar_t* exe,int mode){
    HKEY key=nullptr;const wchar_t* path=L"Software\\Microsoft\\Windows\\CurrentVersion\\Run";
    LONG opened=mode<=0?RegOpenKeyExW(HKEY_CURRENT_USER,path,0,mode<0?KEY_QUERY_VALUE:KEY_SET_VALUE,&key):RegCreateKeyExW(HKEY_CURRENT_USER,path,0,nullptr,0,KEY_SET_VALUE,nullptr,&key,nullptr);
    if(opened==ERROR_FILE_NOT_FOUND && mode<=0)return 0;if(opened!=ERROR_SUCCESS)return -1;
    std::wstring cmd=L"\""+std::wstring(exe)+L"\" --background";LONG result=ERROR_SUCCESS;int enabled=0;
    if(mode<0){wchar_t value[32768]={};DWORD len=sizeof(value),type=0;LONG query=RegQueryValueExW(key,L"ShareScreen",nullptr,&type,(BYTE*)value,&len);if(query==ERROR_SUCCESS && type==REG_SZ && len>=2 && len<=sizeof(value)){value[32767]=0;enabled=cmd==value;}else if(query!=ERROR_FILE_NOT_FOUND)result=query;}
    else if(mode){if(cmd.size()>259)result=ERROR_INVALID_PARAMETER;else result=RegSetValueExW(key,L"ShareScreen",0,REG_SZ,(BYTE*)cmd.c_str(),(DWORD)((cmd.size()+1)*2));}
    else {result=RegDeleteValueW(key,L"ShareScreen");if(result==ERROR_FILE_NOT_FOUND)result=ERROR_SUCCESS;}
    RegCloseKey(key);return result==ERROR_SUCCESS?(mode<0?enabled:0):-1;
}
extern "C" int ss_install_registration(const wchar_t* dir,int remove){std::wstring root(dir),exe=root+L"\\ShareScreenAgent.exe",version(SHARESCREEN_APP_VERSION,&SHARESCREEN_APP_VERSION[std::char_traits<char>::length(SHARESCREEN_APP_VERSION)]); // 安裝版本與主程式狀態列（Rust）一致，例如 0.5.1-dev
if(remove){if(ss_startup(exe.c_str(),0)<0)return 0;LONG deleted=RegDeleteTreeW(HKEY_CURRENT_USER,L"Software\\Microsoft\\Windows\\CurrentVersion\\Uninstall\\ShareScreen");if(deleted!=ERROR_SUCCESS && deleted!=ERROR_FILE_NOT_FOUND)return 0;}else{HKEY key=nullptr;if(RegCreateKeyExW(HKEY_CURRENT_USER,L"Software\\Microsoft\\Windows\\CurrentVersion\\Uninstall\\ShareScreen",0,nullptr,0,KEY_SET_VALUE,nullptr,&key,nullptr)!=ERROR_SUCCESS)return 0;auto value=[&](const wchar_t* k,const std::wstring& v){return RegSetValueExW(key,k,0,REG_SZ,(const BYTE*)v.c_str(),(DWORD)((v.size()+1)*2))==ERROR_SUCCESS;};bool ok=value(L"DisplayName",L"ShareScreen")&&value(L"DisplayVersion",version)&&value(L"Publisher",L"ShareScreen")&&value(L"InstallLocation",root)&&value(L"DisplayIcon",exe)&&value(L"UninstallString",L"\""+root+L"\\Uninstall.exe\" --uninstall");RegCloseKey(key);if(!ok)return 0;}
    wchar_t menu[MAX_PATH];if(SHGetFolderPathW(nullptr,CSIDL_PROGRAMS,nullptr,SHGFP_TYPE_CURRENT,menu)!=S_OK)return 0;std::wstring folder=std::wstring(menu)+L"\\ShareScreen",shortcut=folder+L"\\ShareScreen.lnk";if(remove){if(!DeleteFileW(shortcut.c_str()) && GetLastError()!=ERROR_FILE_NOT_FOUND && GetLastError()!=ERROR_PATH_NOT_FOUND)return 0;if(!RemoveDirectoryW(folder.c_str())){DWORD error=GetLastError();if(error!=ERROR_FILE_NOT_FOUND && error!=ERROR_PATH_NOT_FOUND && error!=ERROR_DIR_NOT_EMPTY)return 0;}return 1;}CreateDirectoryW(folder.c_str(),nullptr);HRESULT hr=CoInitializeEx(nullptr,COINIT_APARTMENTTHREADED);IShellLinkW* link=nullptr;HRESULT result=CoCreateInstance(CLSID_ShellLink,nullptr,CLSCTX_INPROC_SERVER,IID_IShellLinkW,(void**)&link);if(SUCCEEDED(result)){link->SetPath(exe.c_str());link->SetWorkingDirectory(root.c_str());link->SetDescription(L"ShareScreen — 配對、接收與鍵鼠共享");IPersistFile* file=nullptr;result=link->QueryInterface(IID_IPersistFile,(void**)&file);if(SUCCEEDED(result)){result=file->Save(shortcut.c_str(),TRUE);file->Release();}link->Release();}if(SUCCEEDED(hr))CoUninitialize();return SUCCEEDED(result)?1:0;
}

extern "C" int ss_manager_focus(){HWND h=FindWindowW(L"ShareScreenManager",nullptr);if(!h)return 0;ShowWindow(h,SW_RESTORE);SetForegroundWindow(h);return 1;}
// Called by Rust from any thread when the status it reports has changed (Task 5.2).
extern "C" void ss_manager_notify(){
    HWND target=noticeWindow.load();
    if(target)stateNotice.request([&]{return PostMessageW(target,WM_STATE_CHANGED,0,0)!=0;});
}
