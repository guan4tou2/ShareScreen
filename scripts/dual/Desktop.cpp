// Fixed ShareScreen UI checks only. No global input, hooks, or arbitrary commands.
#define WIN32_LEAN_AND_MEAN
#include <windows.h>
#include <cstdio>
#include <string>
#include <fstream>
#include <vector>

static void status(const char* s) {
    std::ofstream("result.tmp") << s << std::endl;
    MoveFileExW(L"result.tmp", L"result", MOVEFILE_REPLACE_EXISTING);
}
static bool waitFor(const char* token) {
    for (int i=0;i<150;i++) {
        std::string value;
        std::ifstream("step") >> value;
        if(value==token)return true;
        if(value=="KEEP" && std::string(token)=="ABC")return true;
        if(value=="STOP")return false;
        Sleep(100);
    }
    return false;
}
// A dedicated Windows edit control. Do not read any other application's text.
static int editor(bool ime){
    FreeConsole();
    WNDCLASSW wc{};
    wc.hInstance=GetModuleHandleW(nullptr);
    wc.lpszClassName=L"ShareScreenTextQA";
    wc.hbrBackground=GetSysColorBrush(COLOR_WINDOW);
    wc.lpfnWndProc=DefWindowProcW;
    RegisterClassW(&wc);
    HWND h=CreateWindowExW(WS_EX_TOPMOST,wc.lpszClassName,L"ShareScreen QA",WS_OVERLAPPED|WS_CAPTION|WS_VISIBLE,
        100,140,480,140,nullptr,nullptr,GetModuleHandleW(nullptr),nullptr);
    HWND field=CreateWindowExW(WS_EX_CLIENTEDGE,L"EDIT",L"",WS_CHILD|WS_VISIBLE|ES_AUTOHSCROLL,
        15,35,420,44,h,nullptr,GetModuleHandleW(nullptr),nullptr);
    if(!h||!field){status("NO_EDITOR");return 21;}
    ShowWindow(h, SW_SHOW);
    BringWindowToTop(h);
    SetForegroundWindow(h);
    SetFocus(field);
    using Disassociate=HANDLE(WINAPI*)(HWND,HANDLE);
    auto disable=(Disassociate)GetProcAddress(LoadLibraryW(L"imm32.dll"),"ImmAssociateContext");
    if(!ime&&disable)disable(field,nullptr);
    if(ime && LOWORD((ULONG_PTR)GetKeyboardLayout(0))!=0x0404){status("NO_TW_IME");return 26;}
    bool latin=false;
    bool ready=false; int stable=0;
    for(int i=0;i<600;i++){
        MSG msg;
        while(PeekMessageW(&msg,nullptr,0,0,PM_REMOVE)){TranslateMessage(&msg);DispatchMessageW(&msg);}
        if(GetForegroundWindow()!=h||GetFocus()!=field){
            if(!ready&&i<100){stable=0;if(i==20)SetForegroundWindow(h);if(GetForegroundWindow()==h)SetFocus(field);Sleep(40);continue;}
            status(!ready?"FOCUS_UNAVAILABLE":"FOCUS_LOST");return 22;
        }
        if(!ready&&++stable<12){Sleep(40);continue;}
        if(!ready){status("EDITOR");ready=true;}
        wchar_t value[16]={};
        GetWindowTextW(field,value,16);
        if(ime && !wcscmp(value,L"中文")){status("ZH_OK");DestroyWindow(h);return 0;}
        if(ime && !latin && !wcscmp(value,L"5j/ jp6")){
            SetWindowTextW(field,L"");latin=true;status("LATIN");
        }
        if(!ime && !wcscmp(value,L"abxc")){status("EDIT_OK");DestroyWindow(h);return 0;}
        Sleep(40);
    }
    status("EDIT_TIMEOUT");return 23;
}
int main(int argc, char** argv){
    bool update=argc==2 && std::string(argv[1])=="update";
    bool inspect=argc==2 && std::string(argv[1])=="inspect";
    bool ime=argc==2 && std::string(argv[1])=="ime";
    bool forward=ime || argc==2 && std::string(argv[1])=="forward";
    bool connect=argc==2 && std::string(argv[1])=="connect";
    bool receive=forward||connect||inspect||update||(argc==2 && std::string(argv[1])=="receive");
    HWND w=FindWindowW(L"ShareScreenControlPad",nullptr);
    HWND manager=FindWindowW(L"ShareScreenManager",nullptr);
    DWORD pid=0, mid=0;
    if(!manager||(!receive&&(!w||!IsWindowVisible(w)))){status("NO_PAD");return 1;}
    GetWindowThreadProcessId(receive?manager:w,&pid);
    GetWindowThreadProcessId(manager,&mid);
    if(!pid||pid!=mid){status("WRONG_APP");return 2;}
    HANDLE process=OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION,FALSE,pid);
    wchar_t path[MAX_PATH]={},expected[MAX_PATH]={};
    DWORD len=MAX_PATH;
    ExpandEnvironmentStringsW(L"%LOCALAPPDATA%\\Programs\\ShareScreen\\ShareScreenAgent.exe",expected,MAX_PATH);
    if(!process||!QueryFullProcessImageNameW(process,0,path,&len)||_wcsicmp(path,expected)){
        status("WRONG_PATH");return 3;
    }
    CloseHandle(process);
    if(forward)return editor(ime);
    if(receive){
        ShowWindow(manager,SW_RESTORE);
        SetForegroundWindow(manager);
        auto press=[&](int id){
            HWND button=GetDlgItem(manager,id);
            DWORD_PTR result=0;
            if(!button||!IsWindowVisible(button)||!IsWindowEnabled(button)||
               !SendMessageTimeoutW(button,BM_CLICK,0,0,SMTO_ABORTIFHUNG,3000,&result)){
                status(("BLOCKED_"+std::to_string(id)).c_str());ExitProcess(8);
            }
            Sleep(550);
        };
        press(40);
        if(connect){
            if(IsWindowVisible(GetDlgItem(manager,2)))press(2);
            for(int i=0;i<150&&IsWindowVisible(GetDlgItem(manager,2));i++)Sleep(100);
            press(45);
            if(!IsWindowVisible(GetDlgItem(manager,53))){status("NO_AUTO");return 24;}
            press(27);
            for(int i=0;i<240;i++){
                HWND pad=FindWindowW(L"ShareScreenControlPad",nullptr);
                if(pad&&IsWindowVisible(pad)){status("CONNECTED");return 0;}
                Sleep(100);
            }
            status("CONNECT_TIMEOUT");return 25;
        }
        if(inspect){
            auto require=[&](int id,bool visible=true){
                HWND b=GetDlgItem(manager,id);
                if(!b||!!IsWindowVisible(b)!=visible){
                    status(("VISIBILITY_"+std::to_string(id)).c_str());ExitProcess(18);
                }
            };
            require(2);require(48);require(34);require(35);require(36);require(37);
            wchar_t title[100]={};
            GetWindowTextW(GetDlgItem(manager,35),title,100);
            if(title[0]!=0x2713){status("WRONG_MODE");return 19;}
            press(41);require(37);
            press(43);require(60);press(61);require(50);require(51);require(52);require(80);require(81);require(37,false);
            press(62);require(50,false);press(63);require(32);press(60);require(4);
            press(48);require(50,false);require(94);press(68);require(67);press(65);press(68);press(66);require(67);press(64);require(67,false);
            press(40);require(35);
            status("UI_OK");return 0;
        }
        if(update){
            if(HWND previous=FindWindowW(L"ShareScreenSetup",nullptr)){
                HWND close=GetDlgItem(previous,103);
                if(!close||!IsWindowEnabled(close)||!IsWindowEnabled(GetDlgItem(previous,101))){
                    status("ALREADY_INSTALLING");return 10;
                }
                PostMessageW(previous,WM_CLOSE,0,0);
                for(int i=0;i<35&&IsWindow(previous);i++)Sleep(100);
                if(IsWindow(previous)){status("INSTALLER_BUSY");return 10;}
            }
            if(IsWindowVisible(GetDlgItem(manager,2)))press(2);
            for(int i=0;i<150&&IsWindowVisible(GetDlgItem(manager,2));i++)Sleep(100);
            if(IsWindowVisible(GetDlgItem(manager,2))||FindWindowW(L"ShareScreenSetup",nullptr)){
                status("STILL_SHARING");return 10;
            }
            press(11);
            for(int i=0;i<40&&IsWindow(manager);i++)Sleep(100);
            if(IsWindow(manager)){status("EXIT_FAILED");return 11;}
            STARTUPINFOW si{};si.cb=sizeof(si);
            PROCESS_INFORMATION pi{};
            wchar_t setup[MAX_PATH]={};
            GetFullPathNameW(L"setup.exe",MAX_PATH,setup,nullptr);
            if(!CreateProcessW(setup,nullptr,nullptr,nullptr,FALSE,0,nullptr,nullptr,&si,&pi)){
                status("INSTALLER_FAILED");return 12;
            }
            CloseHandle(pi.hThread);
            WaitForInputIdle(pi.hProcess,10000);
            manager=FindWindowW(L"ShareScreenSetup",nullptr);
            DWORD owner=0;
            GetWindowThreadProcessId(manager,&owner);
            if(!manager||owner!=pi.dwProcessId){status("NO_SETUP");return 13;}
            press(101);
            for(int i=0;i<150&&!IsWindowEnabled(GetDlgItem(manager,101));i++)Sleep(100);
            if(!IsWindowEnabled(GetDlgItem(manager,101))){status("INSTALL_TIMEOUT");return 13;}
            status("INSTALLED");
            if(!waitFor("VERIFIED")){status("HASH_NOT_VERIFIED");return 14;}
            press(18);
            for(int i=0;i<100&&!FindWindowW(L"ShareScreenManager",nullptr);i++)Sleep(100);
            PostMessageW(manager,WM_CLOSE,0,0);
            WaitForSingleObject(pi.hProcess,4000);
            CloseHandle(pi.hProcess);
            manager=FindWindowW(L"ShareScreenManager",nullptr);
            if(!manager||!GetDlgItem(manager,53)){status("NO_NEW_UI");return 15;}
            ShowWindow(manager,SW_RESTORE);
            press(40);
            if(!IsWindowVisible(GetDlgItem(manager,53))){status("NO_AUTO");return 16;}
            press(53);press(53);
            press(43);press(44);press(42);press(41);press(40);
        }
        // Esc can close the pad before the session is fully released.
        // The manager owns the stop state, regardless of pad lifetime.
        if(IsWindowVisible(GetDlgItem(manager,2)))press(2);
        for(int i=0;i<150&&IsWindowVisible(GetDlgItem(manager,2));i++)Sleep(100);
        for(int i=0;i<50&&!IsWindowEnabled(GetDlgItem(manager,46));++i)Sleep(100);
        press(46);
        press(1);
        for(int i=0;i<60;i++){
            if(IsWindowVisible(GetDlgItem(manager,2))){status("RECEIVING");return 0;}
            Sleep(100);
        }
        status("START_FAILED");return 9;
    }
    if(IsIconic(w))ShowWindow(w,SW_RESTORE);
    SetForegroundWindow(w);
    Sleep(300);
    RECT r{};
    if(!GetClientRect(w,&r)||r.right<200||r.bottom<100||GetForegroundWindow()!=w){
        status("NO_FOCUS");return 4;
    }
    auto send=[&](UINT msg, WPARAM key, LPARAM data=0){
        DWORD id=0;
        GetWindowThreadProcessId(w,&id);
        DWORD_PTR result=0;
        if(id!=pid||GetForegroundWindow()!=w||
            !SendMessageTimeoutW(w,msg,key,data,SMTO_ABORTIFHUNG,500,&result)){
            status("FOCUS_LOST");ExitProcess(5);
        }
    };
    auto tap=[&](int key){send(WM_KEYDOWN,key);Sleep(50);send(WM_KEYUP,key);};
    status("READY");
    if(!waitFor("CLICK"))return 6;
    tap(VK_ESCAPE);
    for(int i=0;i<2;i++){
        auto point=MAKELPARAM(r.right/2,r.bottom/2);
        send(WM_LBUTTONDOWN,MK_LBUTTON,point);
        send(WM_LBUTTONUP,0,point);
        Sleep(150);
    }
    status("CLICKED");
    const char* steps[]={"ABC","EDIT","SHIFT1","SHIFT2","CAPS1","CAPS2","CHORD"};
    for(int i=0;i<7;i++){
        if(i==0&&waitFor("ABC")){
            std::string action; std::ifstream("step") >> action;
            if(action=="ABC")tap(VK_SHIFT);
        }else if(i==0){tap(VK_ESCAPE);return 7;}
        else if(!waitFor(steps[i])){tap(VK_ESCAPE);return 7;}
        else if(i==1){for(int k:{65,66,67,37,88})tap(k);}
        else if(i<4)tap(VK_SHIFT);
        else if(i<6)tap(VK_CAPITAL);
        else {send(WM_KEYDOWN,VK_SHIFT);tap('D');send(WM_KEYUP,VK_SHIFT);}
        status(steps[i]);
    }
    tap(VK_ESCAPE);
    status("DONE");
}
