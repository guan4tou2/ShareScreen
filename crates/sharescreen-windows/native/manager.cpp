#define WIN32_LEAN_AND_MEAN
#define UNICODE
#define _UNICODE
#include <windows.h>
#include <shellapi.h>
#include <shlobj.h>
#include <shobjidl.h>
#include <commdlg.h>
#include <string>
#include <vector>
#include <algorithm>
#include <cstring>
using Action=char*(*)(const char*);using Free=void(*)(char*);
#ifndef WM_DPICHANGED
#define WM_DPICHANGED 0x02E0
#endif
static Action action;static Free free_result;static HWND window;static UINT dpi=96;
static bool setup=false,quiet=false,advanced=false,diag=false,tray_hint=false,op_active=false;
static HFONT font,head,big; // 一般／標題（粗體）／配對碼大字型，全依視窗 DPI 縮放
// 版面基底座標以 96 DPI 為準（客戶區 760 寬）；relayout() 依目前 DPI 與客戶區重算每位子，
// 視窗>>>可在 760x620 邏輯最小值到 800x640 之間自由調整，裁切風險由最小追蹤尺寸擋下。
struct Placed{HWND c;int x,y,w,h,bottom;};static std::vector<Placed> placements;static int S(int v){return MulDiv(v,(int)dpi,96);}
static HWND state_label,next_label,summary_label,btn_start,btn_stop,btn_refresh,btn_exit,startup,notice,hint_label;
static HWND fingerprint,certificate,path_edit,peer_edit,confirmed,btn_trust,peers,btn_copy,btn_export,btn_choose,btn_revoke;
static HWND pair_code_edit,btn_pair_show,btn_pair_cancel,pair_peer_label,pair_status_label,pair_detail_label,pair_allow,pair_deny,view_toggle,diag_toggle,diag_edit;
static HWND details,btn_install,btn_uninstall,btn_close,btn_launch;
static std::vector<HWND> quick_controls,advanced_controls;
static std::vector<std::string> peer_fps; // 完整指紋清單，索引對應下拉選單；撤銷一律使用完整指紋
static std::string last_trusted;
static std::string shown_request; // 目前畫面上顯示的待確認要求權杖；允許／拒絕只使用這個值
static std::string call(const std::string& input){char* p=action(input.c_str());std::string result=p?p:"{\"error\":\"無法取得結果\"}";if(p)free_result(p);return result;}
static std::string utf8(const std::wstring& s){int n=WideCharToMultiByte(CP_UTF8,0,s.c_str(),(int)s.size(),nullptr,0,nullptr,nullptr);std::string out(n,0);if(n)WideCharToMultiByte(CP_UTF8,0,s.c_str(),(int)s.size(),out.data(),n,nullptr,nullptr);return out;}
static std::wstring wide(const std::string& s){int n=MultiByteToWideChar(CP_UTF8,MB_ERR_INVALID_CHARS,s.c_str(),(int)s.size(),nullptr,0);std::wstring out(n,0);if(n)MultiByteToWideChar(CP_UTF8,MB_ERR_INVALID_CHARS,s.c_str(),(int)s.size(),out.data(),n);return out;}
static std::string quote(const std::string& text){std::string out="\"";for(unsigned char c:text){if(c=='"'||c=='\\'){out+='\\';out+=(char)c;}else if(c=='\n')out+="\\n";else if(c=='\r')out+="\\r";else if(c=='\t')out+="\\t";else if(c>=32)out+=(char)c;}return out+'"';}
static std::string field(const std::string& json,const char* key){auto p=json.find(std::string("\"")+key+'"');if(p==std::string::npos)return "";p=json.find(':',p);if(p==std::string::npos)return "";p=json.find_first_not_of(" \t\r\n",p+1);if(p==std::string::npos||json[p]!='"')return "";std::string out;for(++p;p<json.size();p++){char c=json[p];if(c=='"')break;if(c=='\\'&&p+1<json.size()){c=json[++p];if(c=='n')c='\n';if(c=='r')c='\r';if(c=='t')c='\t';}out+=c;}return out;}
static std::wstring text(HWND h){int n=GetWindowTextLengthW(h);std::wstring s(n+1,0);GetWindowTextW(h,s.data(),n+1);s.resize(n);return s;}
static void set(HWND h,const std::string& s){SetWindowTextW(h,wide(s).c_str());}
static void result(const std::string& json){auto error=field(json,"error");auto message=field(json,"message");set(notice,error.empty()?message:error);}
static HWND control(const wchar_t* cls,const wchar_t* title,int id,int x,int y,int w,int h,int bottom,DWORD style=0){HWND c=CreateWindowExW(wcscmp(cls,L"EDIT")==0?WS_EX_CLIENTEDGE:0,cls,title,WS_CHILD|WS_VISIBLE|style,x,y,w,h,window,(HMENU)(INT_PTR)id,GetModuleHandleW(nullptr),nullptr);SendMessageW(c,WM_SETFONT,(WPARAM)font,TRUE);placements.push_back({c,x,y,w,h,bottom});return c;}
static std::wstring choose(bool save){wchar_t path[32768]={};OPENFILENAMEW file={};file.lStructSize=sizeof(file);file.hwndOwner=window;file.lpstrFilter=L"公開憑證 (*.pem)\0*.pem\0\0";file.lpstrFile=path;file.nMaxFile=32768;file.lpstrDefExt=L"pem";file.Flags=OFN_NOCHANGEDIR|OFN_PATHMUSTEXIST|(save?OFN_OVERWRITEPROMPT:OFN_FILEMUSTEXIST);return (save?GetSaveFileNameW(&file):GetOpenFileNameW(&file))?path:L"";}
static void copy(const std::wstring& s){if(!OpenClipboard(window))return;auto mem=GlobalAlloc(GMEM_MOVEABLE,(s.size()+1)*sizeof(wchar_t));if(mem){void* p=GlobalLock(mem);if(p){memcpy(p,s.c_str(),(s.size()+1)*sizeof(wchar_t));GlobalUnlock(mem);EmptyClipboard();if(!SetClipboardData(CF_UNICODETEXT,mem))GlobalFree(mem);}else GlobalFree(mem);}CloseClipboard();}
static void rebuild_peers(int keep=-1){ // 下拉：快速檢視顯示短標籤，撤銷永遠用 peer_fps 的完整指紋
    SendMessageW(peers,CB_RESETCONTENT,0,0);int index=0,restore=0;
    for(const auto& fp:peer_fps){
        std::string label=advanced?fp:("Mac · "+fp.substr(0,std::min<size_t>(8,fp.size())));
        SendMessageW(peers,CB_ADDSTRING,0,(LPARAM)wide(label).c_str());
        if(index==keep)restore=index;index++;
    }SendMessageW(peers,CB_SETCURSEL,restore,0);
}
static void update_fonts(){HWND w=window;if(!w)return;HDC dc=GetDC(w);int unit=GetDeviceCaps(dc,LOGPIXELSY);ReleaseDC(w,dc);
    auto mk=[&](int step,int weight){return CreateFontW(-MulDiv(step*10,unit,72),0,0,0,weight,FALSE,FALSE,FALSE,DEFAULT_CHARSET,OUT_DEFAULT_PRECIS,CLIP_DEFAULT_PRECIS,CLEARTYPE_QUALITY,DEFAULT_PITCH,L"Segoe UI");};
    auto nf=mk(1,FW_NORMAL),nh=mk(1,FW_SEMIBOLD),nb=mk(3,FW_BOLD);
    if(font)DeleteObject(font);if(head)DeleteObject(head);if(big)DeleteObject(big);
    font=nf;head=nh;big=nb;
    for(auto&p:placements){WPARAM f=(WPARAM)font;if(p.c==pair_code_edit)f=(WPARAM)big;else if(p.c==state_label||p.c==next_label)f=(WPARAM)head;SendMessageW(p.c,WM_SETFONT,f,TRUE);}
}
static void relayout(){RECT r{};if(!GetClientRect(window,&r))return;int ch=r.bottom;
    for(auto&p:placements){
        if(p.c==diag_edit){ // 診斷面板：頂部固定，底部隨視窗伸展，永不壓到底部資訊列
            int top=S(408),bottom_=ch-S(126);SetWindowPos(p.c,nullptr,S(p.x),top,S(p.w),std::max(S(36),bottom_-top),SWP_NOZORDER|SWP_NOACTIVATE);continue;
        }
        int y=p.bottom?ch-S(p.bottom+p.h):S(p.y);
        SetWindowPos(p.c,nullptr,S(p.x),y,S(p.w),S(p.h),SWP_NOZORDER|SWP_NOACTIVATE);
    }
}
static void apply_view(){for(HWND c:quick_controls)ShowWindow(c,advanced?SW_HIDE:SW_SHOW);for(HWND c:advanced_controls)ShowWindow(c,advanced?SW_SHOW:SW_HIDE);SetWindowTextW(view_toggle,advanced?L"‹ 返回快速配對":L"進階：憑證與撤銷信任");}
static void refresh(){auto status=call("{\"op\":\"status\"}");set(state_label,field(status,"state_label"));
    if(setup){ // 安裝模式：標題由 Rust 依 fresh/update/--uninstall 給予；這裡只填細節與按鈕可見性
        auto error=field(status,"error");set(details,error.empty()?field(status,"details"):error);
        bool installed=status.find("\"installed\":true")!=std::string::npos;
        bool uninstall=status.find("\"uninstall_mode\":true")!=std::string::npos;
        ShowWindow(btn_install,uninstall?SW_HIDE:SW_SHOW);
        ShowWindow(btn_launch,(installed&&!uninstall)?SW_SHOW:SW_HIDE);
        if(!error.empty())set(notice,error);
        return;
    }
    bool paired=status.find("\"paired\":true")!=std::string::npos,sharing=status.find("\"sharing\":true")!=std::string::npos,stopping=status.find("\"stopping\":true")!=std::string::npos;
    EnableWindow(btn_start,(paired&&!sharing&&!stopping)?TRUE:FALSE);EnableWindow(btn_stop,(sharing||stopping)?TRUE:FALSE);
    EnableWindow(btn_refresh,TRUE);
    // 下一步指引以 manager 的真實狀態為準（Rust next_step 欄位本機推導），避免只因程序已啟動就宣稱就緒。
    std::string next=field(status,"next_step");
    if(next.empty()){
        if(sharing&&!stopping)next="共享進行中；要恢復本機操作請按「停止並恢復本機操作」。";
        else if(!field(status,"pair_request").empty())next="這台 Mac 請求配對；確認對方名稱後按「允許此 Mac」，未允許不會連線。";
        else if(field(status,"pair_status")=="正在完成配對")next="正在完成配對；完成後即可開始共享。";
        else if(field(status,"pair_status")=="配對完成")next="配對完成；之後按「開始共享」即可。";
        else if(!paired)next="下一步：按「顯示一次性配對碼」，到 Mac 輸入配對碼，並在出現要求於本視窗允許。";
        else next="下一步：按「開始共享」，或直接在 Mac 從裝置清單選擇此 Windows。";
    }
    set(next_label,next);
    auto trusted=field(status,"trusted");int count=0;for(size_t p=0;p<trusted.size();){count++;auto e=trusted.find('\n',p);if(e==std::string::npos)break;p=e+1;}
    if(paired)set(summary_label,"已配對 Mac："+std::to_string(count)+" 台；遠端輸入僅來自已配對裝置。");
    else set(summary_label,"尚未配對任何 Mac；遠端輸入功能關閉中。");
    // 快速配對區塊：配對碼只顯示在大字欄位、等待訊息、允許／拒絕按鈕（權杖綁定畫面顯示的要求）
    set(pair_code_edit,field(status,"pair_code"));
    auto peer=field(status,"pair_peer");set(pair_peer_label,peer.empty()?"目前沒有等待核准的 Mac":("等待核准的 Mac："+peer));
    set(pair_status_label,field(status,"pair_status"));set(pair_detail_label,field(status,"pair_detail"));
    auto request=field(status,"pair_request");shown_request=request;
    BOOL pending=request.empty()?FALSE:TRUE;EnableWindow(pair_allow,pending);EnableWindow(pair_deny,pending);
    // 進階：完整指紋與憑證路徑（唯讀輸出，不覆寫任何使用者正在編輯的輸入欄位）
    set(fingerprint,field(status,"fingerprint"));set(certificate,field(status,"certificate"));
    SendMessageW(startup,BM_SETCHECK,status.find("\"startup\":true")!=std::string::npos?BST_CHECKED:BST_UNCHECKED,0);
    EnableWindow(startup,paired?TRUE:FALSE); // 未配對時不提供自動啟動勾選；不因操作配對而改動啟動偏好
    if(trusted!=last_trusted){last_trusted=trusted;int selected=(int)SendMessageW(peers,CB_GETCURSEL,0,0);std::string old=(selected>=0&&selected<(int)peer_fps.size())?peer_fps[(size_t)selected]:"";peer_fps.clear();size_t start=0;
        while(start<trusted.size()){auto end=trusted.find('\n',start);auto item=trusted.substr(start,end==std::string::npos?end:end-start);if(!item.empty())peer_fps.push_back(item);if(end==std::string::npos)break;start=end+1;}
        auto previous=std::find(peer_fps.begin(),peer_fps.end(),old);rebuild_peers(previous==peer_fps.end()?0:(int)(previous-peer_fps.begin()));
    }
    if(diag){auto summary=call("{\"op\":\"diagnostics\"}");auto text=field(summary,"diagnostic_summary");auto error=field(summary,"error");
        set(diag_edit,text.empty()?(error.empty()?"診斷摘要無法更新；請稍候再展開。":error):text);}
}
static NOTIFYICONDATAW tray={};
static void tray_add(){tray.cbSize=sizeof(tray);tray.hWnd=window;tray.uID=1;tray.uFlags=NIF_MESSAGE|NIF_ICON|NIF_TIP;tray.uCallbackMessage=WM_APP+1;tray.hIcon=LoadIconW(nullptr,IDI_APPLICATION);wcscpy_s(tray.szTip,L"ShareScreen — 開啟、配對或停止共享");Shell_NotifyIconW(NIM_ADD,&tray);}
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
static LRESULT CALLBACK proc(HWND h,UINT msg,WPARAM wp,LPARAM lp){
    if(msg==WM_CREATE){window=h;HDC dc=GetDC(h);dpi=(UINT)GetDeviceCaps(dc,LOGPIXELSY);ReleaseDC(h,dc);
        update_fonts();
        state_label=control(L"STATIC",L"正在準備…",0,16,12,688,26,0);
        next_label=control(L"STATIC",L"",0,16,42,688,22,0);SendMessageW(next_label,WM_SETFONT,(WPARAM)head,TRUE);
        summary_label=control(L"STATIC",L"",0,16,66,688,22,0);
        if(setup){
            details=control(L"EDIT",L"正在讀取目前安裝狀態…",0,16,44,688,190,0,ES_READONLY|ES_MULTILINE|WS_VSCROLL|WS_TABSTOP);
            notice=control(L"STATIC",L"",0,16,244,688,60,0);
            btn_install=control(L"BUTTON",L"安裝／更新",101,16,0,180,34,12,WS_TABSTOP);
            btn_launch=control(L"BUTTON",L"開啟 ShareScreen",18,208,0,210,34,12,WS_TABSTOP);
            btn_uninstall=control(L"BUTTON",L"解除安裝…",102,430,0,140,34,12,WS_TABSTOP);
            btn_close=control(L"BUTTON",L"關閉",103,582,0,122,34,12,WS_TABSTOP);
            ShowWindow(btn_launch,SW_HIDE);
            refresh();return 0;
        }
        btn_start=control(L"BUTTON",L"開始共享",1,16,96,230,36,0,WS_TABSTOP);
        btn_stop=control(L"BUTTON",L"停止並恢復本機操作",2,264,96,200,36,0,WS_TABSTOP);
        btn_refresh=control(L"BUTTON",L"重新整理",3,482,96,120,36,0,WS_TABSTOP);
        // 快速配對（預設檢視，佔 y140–330 區域）
        pair_code_edit=control(L"EDIT",L"",0,16,140,220,56,0,ES_READONLY|ES_MULTILINE|ES_CENTER);quick_controls.push_back(pair_code_edit);
        btn_pair_show=control(L"BUTTON",L"顯示一次性配對碼",12,248,148,200,36,0,WS_TABSTOP);quick_controls.push_back(btn_pair_show);
        btn_pair_cancel=control(L"BUTTON",L"取消配對",13,462,148,150,36,0,WS_TABSTOP);quick_controls.push_back(btn_pair_cancel);
        pair_peer_label=control(L"STATIC",L"目前沒有等待核准的 Mac",0,16,208,688,22,0);quick_controls.push_back(pair_peer_label);
        pair_status_label=control(L"STATIC",L"",0,16,232,688,22,0);quick_controls.push_back(pair_status_label);
        pair_detail_label=control(L"STATIC",L"",0,16,256,688,22,0);quick_controls.push_back(pair_detail_label);
        pair_allow=control(L"BUTTON",L"允許此 Mac",14,16,284,170,34,0,WS_TABSTOP);quick_controls.push_back(pair_allow);
        pair_deny=control(L"BUTTON",L"拒絕",15,196,284,110,34,0,WS_TABSTOP);quick_controls.push_back(pair_deny);
        // 進階（收合檢視：手動憑證／完整指紋／撤銷信任／自動啟動）
        advanced_controls.push_back(control(L"STATIC",L"本機指紋 (SHA-256)",0,16,146,140,20,0));
        fingerprint=control(L"EDIT",L"",0,164,142,400,28,0,ES_READONLY|ES_AUTOHSCROLL);advanced_controls.push_back(fingerprint);
        btn_copy=control(L"BUTTON",L"複製指紋",5,576,142,128,28,0,WS_TABSTOP);advanced_controls.push_back(btn_copy);
        advanced_controls.push_back(control(L"STATIC",L"本機公開憑證",0,16,184,140,20,0));
        certificate=control(L"EDIT",L"",0,164,180,400,28,0,ES_READONLY|ES_AUTOHSCROLL);advanced_controls.push_back(certificate);
        btn_export=control(L"BUTTON",L"匯出 .pem",6,576,180,128,28,0,WS_TABSTOP);advanced_controls.push_back(btn_export);
        advanced_controls.push_back(control(L"STATIC",L"選擇 Mac 匯出的憑證",0,16,226,140,20,0));
        path_edit=control(L"EDIT",L"",0,164,222,400,28,0,ES_AUTOHSCROLL|WS_TABSTOP);advanced_controls.push_back(path_edit);
        btn_choose=control(L"BUTTON",L"選擇檔案",7,576,222,128,28,0,WS_TABSTOP);advanced_controls.push_back(btn_choose);
        advanced_controls.push_back(control(L"STATIC",L"貼入 Mac 畫面顯示的指紋",0,16,268,140,20,0));
        peer_edit=control(L"EDIT",L"",0,164,264,400,28,0,ES_AUTOHSCROLL|WS_TABSTOP);SendMessageW(peer_edit,EM_SETLIMITTEXT,64,0);advanced_controls.push_back(peer_edit);
        confirmed=control(L"BUTTON",L"我已在 Mac 畫面核對指紋",8,16,302,320,26,0,BS_AUTOCHECKBOX|WS_TABSTOP);advanced_controls.push_back(confirmed);
        btn_trust=control(L"BUTTON",L"核對後信任 Mac",9,360,300,190,30,0,WS_TABSTOP);advanced_controls.push_back(btn_trust);
        peers=control(L"COMBOBOX",L"",0,16,338,330,200,0,CBS_DROPDOWNLIST|WS_VSCROLL|WS_TABSTOP);advanced_controls.push_back(peers);
        btn_revoke=control(L"BUTTON",L"撤銷所選信任",10,360,338,190,28,0,WS_TABSTOP);advanced_controls.push_back(btn_revoke);
        // 摺疊開關列（快速配對／進階互斥；診斷獨立收合）
        view_toggle=control(L"BUTTON",L"進階：憑證與撤銷信任",16,16,376,320,28,0,WS_TABSTOP);
        diag_toggle=control(L"BUTTON",L"診斷詳情（IP／螢幕）",19,352,376,220,28,0,WS_TABSTOP);
        diag_edit=control(L"EDIT",L"",0,16,408,688,66,126,ES_READONLY|ES_MULTILINE|WS_VSCROLL|WS_TABSTOP);ShowWindow(diag_edit,SW_HIDE);
        // 底部資訊與控制（對齊視窗底緣，永不被版面擠出）
        notice=control(L"STATIC",L"",0,16,0,688,44,72);
        hint_label=control(L"STATIC",L"關閉視窗會縮小到通知區，共享不中斷；要完全離開請按「離開 ShareScreen」。",0,16,0,688,20,44);
        btn_exit=control(L"BUTTON",L"離開 ShareScreen",11,16,0,170,28,12,WS_TABSTOP);
        startup=control(L"BUTTON",L"登入 Windows 後自動啟動（需先完成配對；不在配對流程中）",4,200,0,460,24,14,BS_AUTOCHECKBOX|WS_TABSTOP);
        apply_view();tray_add();SetTimer(h,1,1000,nullptr);refresh();return 0;
    }
    if(msg==WM_SIZE){if(wp!=SIZE_MINIMIZED)relayout();DefWindowProcW(h,msg,wp,lp);return 0;}
    if(msg==WM_DPICHANGED){UINT nd=HIWORD(wp);if(nd){dpi=nd;update_fonts();relayout();if(lp){auto rect=(RECT*)lp;SetWindowPos(h,nullptr,rect->left,rect->top,rect->right-rect->left,rect->bottom-rect->top,SWP_NOZORDER|SWP_NOACTIVATE);}}return 0;}
    if(msg==WM_TIMER){refresh();return 0;}
    if(msg==WM_APP+1){if(lp==WM_LBUTTONDBLCLK||lp==WM_LBUTTONUP){ShowWindow(h,SW_RESTORE);SetForegroundWindow(h);}if(lp==WM_RBUTTONUP){POINT p;GetCursorPos(&p);auto menu=CreatePopupMenu();AppendMenuW(menu,MF_STRING,20,L"開啟 ShareScreen");AppendMenuW(menu,MF_STRING,2,L"停止並釋放輸入");AppendMenuW(menu,MF_STRING,11,L"離開");SetForegroundWindow(h);int selected=TrackPopupMenu(menu,TPM_RETURNCMD|TPM_NONOTIFY,p.x,p.y,0,h,nullptr);DestroyMenu(menu);if(selected==20){ShowWindow(h,SW_RESTORE);SetForegroundWindow(h);}else if(selected)SendMessageW(h,WM_COMMAND,selected,0);}return 0;}
    if(msg==WM_APP+2){ // 背景安裝／解除安裝／開啟完成（或失敗）；指標由此唯一接收點釋放
        auto* p=(Pending*)lp;std::string reply=p?p->result:std::string();delete p;
        op_active=false;restore_setup_buttons();result(reply);refresh();
        if(reply.find("\"close\":true")!=std::string::npos)DestroyWindow(h);
        return 0;
    }
    if(msg==WM_COMMAND){int id=LOWORD(wp);if(HIWORD(wp)!=BN_CLICKED&&id!=11&&id!=2)return 0;
        if(id==1)result(call("{\"op\":\"start\"}"));else if(id==2)result(call("{\"op\":\"stop\"}"));else if(id==3)refresh();
        else if(id==4)result(call(std::string("{\"op\":\"startup\",\"enabled\":")+(SendMessageW(startup,BM_GETCHECK,0,0)==BST_CHECKED?"true}":"false}")));
        else if(id==5)copy(text(fingerprint));else if(id==6){auto dst=choose(true);if(!dst.empty())result(call("{\"op\":\"export\",\"path\":"+quote(utf8(dst))+"}"));}
        else if(id==7){auto file=choose(false);if(!file.empty())SetWindowTextW(path_edit,file.c_str());}
        else if(id==9){if(SendMessageW(confirmed,BM_GETCHECK,0,0)!=BST_CHECKED){set(notice,"請先在 Mac 畫面核對指紋");return 0;}result(call("{\"op\":\"trust\",\"path\":"+quote(utf8(text(path_edit)))+",\"fingerprint\":"+quote(utf8(text(peer_edit)))+"}"));refresh();}
        else if(id==10){int selected=(int)SendMessageW(peers,CB_GETCURSEL,0,0);if(selected>=0&&selected<(int)peer_fps.size()){result(call("{\"op\":\"revoke\",\"fingerprint\":"+quote(peer_fps[(size_t)selected])+"}"));refresh();}}
        else if(id==12)result(call("{\"op\":\"pair_start\"}"));
        else if(id==13)result(call("{\"op\":\"pair_cancel\"}"));
        else if(id==14||id==15){if(shown_request.empty())return 0; // 只核准畫面上正在顯示的要求權杖，避免舊點擊核准較新的要求
            result(call(std::string(id==14?"{\"op\":\"pair_approve\"":"{\"op\":\"pair_reject\"")+",\"request_id\":"+quote(shown_request)+"}"));refresh();}
        else if(id==16){advanced=!advanced;apply_view();}
        else if(id==19){diag=!diag;ShowWindow(diag_edit,diag?SW_SHOW:SW_HIDE);SetWindowTextW(diag_toggle,diag?L"收起診斷詳情":L"診斷詳情（IP／螢幕）");if(diag)refresh();}
        else if(id==18)result(call("{\"op\":\"launch\"}"));
        else if(id==11){if(!setup)call("{\"op\":\"stop\"}");DestroyWindow(h);}
        else if(id==101)begin_op("{\"op\":\"install\"}");
        else if(id==102){if(MessageBoxW(h,L"確定要解除安裝 ShareScreen？\n\n會移除：程式檔案與解除安裝登記。\n會保留：配對資料、憑證與其他你加入的檔案。",L"解除安裝確認",MB_YESNO|MB_ICONWARNING|MB_DEFBUTTON2)==IDYES)begin_op("{\"op\":\"uninstall\"}");}
        else if(id==103){if(op_active){set(notice,"動作仍在執行，無法關閉；請等待完成或失敗訊息。");return 0;}DestroyWindow(h);}
        return 0;
    }
    if(msg==WM_CLOSE){
        if(setup){if(op_active){set(notice,"動作仍在執行，無法關閉；請等待完成或失敗訊息。");return 0;}DestroyWindow(h);return 0;}
        if(!tray_hint){tray_hint=true;tray.uFlags|=NIF_INFO;wcscpy_s(tray.szInfo,L"ShareScreen 已縮小到通知區；共享與配對持續運作。要完全離開，請在視窗或通知區選「離開」。");wcscpy_s(tray.szInfoTitle,L"ShareScreen");tray.dwInfoFlags=NIIF_INFO;Shell_NotifyIconW(NIM_MODIFY,&tray);}
        ShowWindow(h,SW_HIDE);return 0;
    }
    if(msg==WM_GETMINMAXINFO){auto info=(MINMAXINFO*)lp;info->ptMinTrackSize=setup?POINT{S(660),S(400)}:POINT{S(760),S(620)};return 0;}
    if(msg==WM_DESTROY){KillTimer(h,1);if(!setup)Shell_NotifyIconW(NIM_DELETE,&tray);if(font)DeleteObject(font);if(head)DeleteObject(head);if(big)DeleteObject(big);PostQuitMessage(0);return 0;}
    return DefWindowProcW(h,msg,wp,lp);
}
extern "C" int ss_manager_show(Action a,Free f,int is_setup,int hidden){action=a;free_result=f;setup=is_setup!=0;quiet=hidden!=0;advanced=false;diag=false;tray_hint=false;op_active=false;placements.clear();quick_controls.clear();advanced_controls.clear();peer_fps.clear();last_trusted.clear();const wchar_t* cls=setup?L"ShareScreenSetup":L"ShareScreenManager";if(HWND old=FindWindowW(cls,nullptr)){ShowWindow(old,SW_RESTORE);SetForegroundWindow(old);return 0;}WNDCLASSW c={};c.lpfnWndProc=proc;c.hInstance=GetModuleHandleW(nullptr);c.lpszClassName=cls;c.hCursor=LoadCursorW(nullptr,IDC_ARROW);c.hIcon=LoadIconW(nullptr,IDI_APPLICATION);c.hbrBackground=(HBRUSH)(COLOR_WINDOW+1);RegisterClassW(&c);
    DWORD style=WS_OVERLAPPEDWINDOW;RECT rc={0,0,760,setup?470:600};AdjustWindowRectEx(&rc,style,FALSE,0);
    font=nullptr;head=nullptr;big=nullptr;
    HWND h=CreateWindowW(cls,setup?L"ShareScreen 安裝程式":L"ShareScreen — Windows",style,CW_USEDEFAULT,CW_USEDEFAULT,rc.right-rc.left,rc.bottom-rc.top,nullptr,nullptr,c.hInstance,nullptr);if(!h)return 1;
    RECT wr{};GetWindowRect(h,&wr);MONITORINFO mi={};mi.cbSize=sizeof(mi);if(GetMonitorInfoW(MonitorFromWindow(h,MONITOR_DEFAULTTONEAREST),&mi)){ // 初始位置收斂在有效工作區內
        int w=std::min(wr.right-wr.left,mi.rcWork.right-mi.rcWork.left),ht=std::min(wr.bottom-wr.top,mi.rcWork.bottom-mi.rcWork.top);
        int x=std::max(mi.rcWork.left,std::min(wr.left,mi.rcWork.right-w)),y=std::max(mi.rcWork.top,std::min(wr.top,mi.rcWork.bottom-ht));
        SetWindowPos(h,nullptr,x,y,w,ht,SWP_NOZORDER|SWP_NOACTIVATE);
    }
    ShowWindow(h,quiet?SW_HIDE:SW_SHOW);MSG msg;while(GetMessageW(&msg,nullptr,0,0)>0){if(!IsDialogMessageW(h,&msg)){TranslateMessage(&msg);DispatchMessageW(&msg);}}return 0;}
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
extern "C" int ss_install_registration(const wchar_t* dir,int remove){std::wstring root(dir),exe=root+L"\\ShareScreenAgent.exe",version(SHARESCREEN_APP_VERSION,SHARESCREEN_APP_VERSION+std::char_traits<char>::length(SHARESCREEN_APP_VERSION)); // 安裝版本與主程式狀態列（Rust）一致，例如 0.5.1-dev
if(remove){if(ss_startup(exe.c_str(),0)<0)return 0;LONG deleted=RegDeleteTreeW(HKEY_CURRENT_USER,L"Software\\Microsoft\\Windows\\CurrentVersion\\Uninstall\\ShareScreen");if(deleted!=ERROR_SUCCESS && deleted!=ERROR_FILE_NOT_FOUND)return 0;}else{HKEY key=nullptr;if(RegCreateKeyExW(HKEY_CURRENT_USER,L"Software\\Microsoft\\Windows\\CurrentVersion\\Uninstall\\ShareScreen",0,nullptr,0,KEY_SET_VALUE,nullptr,&key,nullptr)!=ERROR_SUCCESS)return 0;auto value=[&](const wchar_t* k,const std::wstring& v){return RegSetValueExW(key,k,0,REG_SZ,(const BYTE*)v.c_str(),(DWORD)((v.size()+1)*2))==ERROR_SUCCESS;};bool ok=value(L"DisplayName",L"ShareScreen")&&value(L"DisplayVersion",version)&&value(L"Publisher",L"ShareScreen")&&value(L"InstallLocation",root)&&value(L"DisplayIcon",exe)&&value(L"UninstallString",L"\""+root+L"\\Uninstall.exe\" --uninstall");RegCloseKey(key);if(!ok)return 0;}
    wchar_t menu[MAX_PATH];if(SHGetFolderPathW(nullptr,CSIDL_PROGRAMS,nullptr,SHGFP_TYPE_CURRENT,menu)!=S_OK)return 0;std::wstring folder=std::wstring(menu)+L"\\ShareScreen",shortcut=folder+L"\\ShareScreen.lnk";if(remove){if(!DeleteFileW(shortcut.c_str()) && GetLastError()!=ERROR_FILE_NOT_FOUND && GetLastError()!=ERROR_PATH_NOT_FOUND)return 0;if(!RemoveDirectoryW(folder.c_str())){DWORD error=GetLastError();if(error!=ERROR_FILE_NOT_FOUND && error!=ERROR_PATH_NOT_FOUND && error!=ERROR_DIR_NOT_EMPTY)return 0;}return 1;}CreateDirectoryW(folder.c_str(),nullptr);HRESULT hr=CoInitializeEx(nullptr,COINIT_APARTMENTTHREADED);IShellLinkW* link=nullptr;HRESULT result=CoCreateInstance(CLSID_ShellLink,nullptr,CLSCTX_INPROC_SERVER,IID_IShellLinkW,(void**)&link);if(SUCCEEDED(result)){link->SetPath(exe.c_str());link->SetWorkingDirectory(root.c_str());link->SetDescription(L"ShareScreen — 配對、接收與鍵鼠共享");IPersistFile* file=nullptr;result=link->QueryInterface(IID_IPersistFile,(void**)&file);if(SUCCEEDED(result)){result=file->Save(shortcut.c_str(),TRUE);file->Release();}link->Release();}if(SUCCEEDED(hr))CoUninitialize();return SUCCEEDED(result)?1:0;
}

extern "C" int ss_manager_focus(){HWND h=FindWindowW(L"ShareScreenManager",nullptr);if(!h)return 0;ShowWindow(h,SW_RESTORE);SetForegroundWindow(h);return 1;}
