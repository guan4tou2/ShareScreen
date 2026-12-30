// Compile separately on Windows. Uses only fixture replies and its own test window.
#define SHARESCREEN_APP_VERSION "fixture"
#include "../manager.cpp"
#include <cstdio>
static bool connected=false,controller=false,video=false;
static char* fixture(const char* command){
 if(strstr(command,"diagnostics"))return _strdup(R"({"received":"59.8","painted":"59.5","metrics":"接收畫面  59.8 fps     提交呈現  59.5 fps     解碼  4.2 ms     1920×1080","diagnostic_summary":"ShareScreen Windows 診斷摘要\n版本：測試版\n配對：已配對\nWindows 螢幕 1：1920×1080\nWindows 介面 1：USB4，已啟用，IP 192.0.2.1"})");
 if(controller)return _strdup(video?R"({"paired":true,"out_busy":true,"out_connected":true,"can_share":true})":R"({"paired":true,"out_busy":true,"out_connected":true})");
 return _strdup(connected?R"({"paired":true,"sharing":true,"state":"windows","workspace_token":"123","mode_access":true,"editable":true})":R"({"paired":true,"trusted":"0123456789abcdef","sharing":false})");
}
static int errors=0;
// The SSH desktop itself can be hidden. Check the control's own visibility bit.
static bool shown(HWND h){return h && (GetWindowLongPtrW(h,GWL_STYLE)&WS_VISIBLE)!=0;}
static void check(bool ok,const char* what){
 if(!ok){printf("FAIL %s\n",what);errors++;}
}
// What a control covers on screen: its rectangle cut by its window region, if it has one.
static bool area(HWND c,RECT& out){
 GetWindowRect(c,&out);RECT box;
 const int kind=GetWindowRgnBox(c,&box);
 if(kind==NULLREGION||(kind!=ERROR&&IsRectEmpty(&box)))return false;
 if(kind!=ERROR){OffsetRect(&box,out.left,out.top);out=box;}
 return true;
}
static void inspect(){
 for(auto& p:placements){
  RECT a;
  if(!shown(p.c)||!area(p.c,a))continue;
  for(auto& q:placements){
   if(p.c==q.c)break;
   RECT b,overlap;
   if(!shown(q.c)||!area(q.c,b))continue;
   if(IntersectRect(&overlap,&a,&b)){
    printf("page=%d overlap %d,%d with %d,%d\n",page,p.x,p.y,q.x,q.y);errors++;
   }
  }
 }
}
// With SS_SHOT set, save the client area as a BMP so a person can review the layout.
static void shot(HWND h,const char* name){
 char dir[MAX_PATH];if(!GetEnvironmentVariableA("SS_SHOT",dir,MAX_PATH))return;
 RedrawWindow(h,nullptr,nullptr,RDW_INVALIDATE|RDW_UPDATENOW|RDW_ALLCHILDREN);
 RECT r;GetClientRect(h,&r);
 // A DIB section works without a display, which an SSH session does not have.
 BITMAPINFOHEADER info{sizeof(info),r.right,r.bottom,1,24,BI_RGB};
 void* bits=nullptr;HDC mem=CreateCompatibleDC(nullptr);
 HBITMAP bmp=CreateDIBSection(mem,(BITMAPINFO*)&info,DIB_RGB_COLORS,&bits,nullptr,0);auto old=SelectObject(mem,bmp);
 SendMessageW(h,WM_PRINT,(WPARAM)mem,PRF_CLIENT|PRF_ERASEBKGND);
 for(auto& p:placements){
  RECT c,seen;if(!shown(p.c)||!area(p.c,seen))continue;
  GetWindowRect(p.c,&c);OffsetRect(&seen,-c.left,-c.top);MapWindowPoints(nullptr,h,(POINT*)&c,2);
  // Draw only the part the control's window region lets through, as the screen does.
  int saved=SaveDC(mem);SetViewportOrgEx(mem,c.left,c.top,nullptr);IntersectClipRect(mem,seen.left,seen.top,seen.right,seen.bottom);
  SendMessageW(p.c,WM_PRINT,(WPARAM)mem,PRF_CLIENT|PRF_NONCLIENT|PRF_ERASEBKGND|PRF_CHILDREN);
  RestoreDC(mem,saved);
 }
 GdiFlush();
 const size_t size=size_t((r.right*3+3)&~3)*r.bottom;
 BITMAPFILEHEADER file{0x4D42,DWORD(sizeof(BITMAPFILEHEADER)+sizeof(info)+size),0,0,DWORD(sizeof(BITMAPFILEHEADER)+sizeof(info))};
 std::string path=std::string(dir)+"\\"+name+".bmp";
 if(FILE* f=fopen(path.c_str(),"wb")){fwrite(&file,sizeof(file),1,f);fwrite(&info,sizeof(info),1,f);fwrite(bits,1,size,f);fclose(f);}
 SelectObject(mem,old);DeleteObject(bmp);DeleteDC(mem);
}
int main(){
 rpc.action=fixture;rpc.release=[](char* p){free(p);};
 WNDCLASSW c{};c.hInstance=GetModuleHandleW(nullptr);c.lpfnWndProc=proc;c.lpszClassName=L"ShareScreenFixture";
 RegisterClassW(&c);
 HWND test=CreateWindowW(c.lpszClassName,L"Test",WS_OVERLAPPEDWINDOW,0,0,1024,840,nullptr,nullptr,c.hInstance,nullptr);
 if(!test)return 2;
 ShowWindow(test,SW_SHOWNOACTIVATE);ShowWindow(test,SW_SHOWNOACTIVATE);printf("controls=%zu paired=%d visible=%d\n",placements.size(),int(hasPeers),int(shown(test)));
 auto click=[&](int id){SendMessageW(GetDlgItem(test,id),BM_CLICK,0,0);inspect();};
 check(text(badge)==L"未連線","idle badge");
 check(shown(out_peer)&&!shown(out_code)&&!shown(btn_start),"paired");
 check(SendMessageW(out_peer,LB_GETCOUNT,0,0)==1&&SendMessageW(out_peer,LB_GETCURSEL,0,0)==0&&chosenPeer()==L"已配對裝置 1（01234567）","paired cards");
 check(!shown(out_ip)&&shown(manualAddress),"automatic first");
 click(53);check(shown(out_ip),"manual");
 SetWindowTextW(out_ip,L"169.254.1.1");
 click(53);check(!shown(out_ip)&&text(out_ip).empty(),"clear stale address");
 click(49);check(shown(out_code),"pair");
 click(46);check(shown(btn_start)&&!shown(out_ip),"receive");
 click(45);check(shown(out_ip),"control");
 {
   RECT a,b;GetWindowRect(roles[0],&a);GetWindowRect(roles[1],&b);
   check(a.top==b.top&&b.left-a.right==S(3)&&a.right-a.left==b.right-b.left,"role switch is one row of two segments");
 }
 shot(test,"home-paired");
 for(int i=40;i<45;i++){
   click(i);
   if(i==43){
      check(shown(startup)&&shown(sectionDisplay)&&shown(clipboard_note)&&shown(GetDlgItem(test,80))&&shown(GetDlgItem(test,81)),"one settings page");
      check(!GetDlgItem(test,60)&&!GetDlgItem(test,63),"no settings categories");
      // The page is taller than the window: it scrolls, and the footer stays clear.
      check(settingsMax()>0,"settings scrolls");
      RECT files;check(!area(GetDlgItem(test,31),files),"files card below the fold");
      scrollSettings(100000);check(settingsScroll==settingsMax(),"scroll to the end");
      check(area(GetDlgItem(test,31),files),"files card in view");
      RECT general;check(!area(startup,general),"general card above the fold");
      shot(test,"settings-end");
      revealSetting(startup);check(settingsScroll<=SET_GENERAL&&area(startup,general),"focus scrolls back");
      revealSetting(GetDlgItem(test,52));RECT swap;check(area(GetDlgItem(test,52),swap),"focus scrolls down");
      scrollSettings(0);
      speedSettings(test,22,16,false);
      check(SendDlgItemMessageW(test,80,TBM_GETPOS,0,0)==22&&SendDlgItemMessageW(test,81,TBM_GETPOS,0,0)==16,"speed values");}
   if(i==44){click(65);check(text(diag_edit).find(L"USB4")!=std::wstring::npos&&text(diag_edit).find(L"版本")==std::wstring::npos,"network only");
      click(66);check(shown(GetDlgItem(test,67))&&text(diag_edit).find(L"版本")!=std::wstring::npos,"copy report");
      click(64);check(!shown(GetDlgItem(test,67))&&text(diagNote).find(L"4.2")!=std::wstring::npos,"overview");check(text(GetDlgItem(test,94))==L"59.5 fps","painted");
      click(68);check(shown(GetDlgItem(test,67))&&!shown(GetDlgItem(test,94)),"diagnostic shortcut");click(64);}
   for(int id=50;id<=52;id++)check(shown(GetDlgItem(test,id))==(i==43),"input settings visibility");
 }
 controller=true;refresh();click(41);
 check(!shown(GetDlgItem(test,38))&&text(screen_info).find(L"未開放")!=std::wstring::npos,"input only");
 video=true;refresh();click(40);
 check(link.link==sharescreen::Link::active&&stageAt==3,"diagram while controlling");
 {
   BOOL motion=TRUE;SystemParametersInfoW(SPI_GETCLIENTAREAANIMATION,0,&motion,0);
   check(heroAnimating==bool(motion),"diagram moves unless animations are off");
   click(41);check(!heroAnimating,"no animation off Home");click(40);
 }
 shot(test,"home-controlling");
 check(shown(GetDlgItem(test,38))&&!shown(out_ip),"share from home");
 click(41);check(shown(GetDlgItem(test,38)),"share from screens");
 controller=false;
 set(screen_info,"版本\n位址");check(text(screen_info)==L"版本\r\n位址","edit box line breaks");
 startNotice=true;set(notice,"正在啟動，請等待狀態更新。");
 connected=true;refresh();click(40);
 check(text(notice).empty()&&!startNotice,"start notice clears once connected");
 check(text(badge)==L"已連線","connected badge");
 check(shown(detail_button)&&shown(GetDlgItem(test,37)),"connected home");
 shot(test,"home-controlled");
 click(41);
 check(shown(btn_stop)&&shown(GetDlgItem(test,37)),"active");
 shot(test,"displays");click(43);shot(test,"settings");click(44);shot(test,"diagnostics");
 // The palette follows Windows' app theme and comes straight from the shared tokens unless high contrast is on.
 {
   applyPalette(test);refresh();
   if(!systemContrast){
     check(darkUI==!systemLight(),"follows the app theme");
     check(palette==(systemLight()?&WorkspaceUI::lightPalette:&WorkspaceUI::darkPalette),"palette choice");
     check(canvasColor==rgb24(palette->window)&&panelColor==rgb24(palette->card),"palette");
     check(accentColor==rgb24(palette->accent),"accent");
   }
   for(int width:{1024,1150,1400}){
   SetWindowPos(test,nullptr,0,0,S(width),S(840),SWP_NOMOVE|SWP_NOZORDER|SWP_NOACTIVATE);
   for(int i=40;i<45;i++){
     click(i);
     if(i==43){for(int s=0;s<=settingsMax()+40;s+=40){scrollSettings(s);inspect();}scrollSettings(0);}
     if(i==44)for(int id=64;id<67;id++)click(id);
   }
   click(40);
   RECT client,left,right;
   GetClientRect(test,&client);
   GetWindowRect(GetDlgItem(test,34),&left);
   GetWindowRect(GetDlgItem(test,35),&right);
   check(abs((right.right-left.left)-(client.right-S(SIDE)-2*S(20)))<=1,"responsive modes");
   check(left.left-client.left>=S(SIDE),"content right of the sidebar");
   check(abs(right.left-left.right-S(WorkspaceUI::gutter))<=1,"mode gap");
   }
 }
 // Screen readers: tabs are page tabs with the current one selected, the diagram has a name.
 {
   auto acc=[](HWND c,long& role,long& state,std::wstring& name){
     IAccessible* a=nullptr;role=state=-1;name.clear();
     if(FAILED(AccessibleObjectFromWindow(c,OBJID_CLIENT,IID_IAccessible,(void**)&a))||!a)return false;
     VARIANT self;self.vt=VT_I4;self.lVal=CHILDID_SELF;VARIANT v;VariantInit(&v);BSTR n=nullptr;
     if(SUCCEEDED(a->get_accRole(self,&v))&&v.vt==VT_I4)role=v.lVal;VariantInit(&v);
     if(SUCCEEDED(a->get_accState(self,&v))&&v.vt==VT_I4)state=v.lVal;
     if(SUCCEEDED(a->get_accName(self,&n))&&n){name=n;SysFreeString(n);}
     a->Release();return true;
   };
   long role,state;std::wstring name;
   click(40);
   check(acc(pages[0],role,state,name)&&role==ROLE_SYSTEM_PAGETAB&&(state&STATE_SYSTEM_SELECTED),"home tab selected");
   check(acc(pages[1],role,state,name)&&role==ROLE_SYSTEM_PAGETAB&&!(state&STATE_SYSTEM_SELECTED),"other tab not selected");
   check(acc(heroView,role,state,name)&&name.rfind(L"連線圖：",0)==0,"diagram name");
   check(acc(screen_info,role,state,name)&&name==L"螢幕與連線資訊","info box name");
   click(41);
   check(acc(pages[1],role,state,name)&&(state&STATE_SYSTEM_SELECTED)&&acc(pages[0],role,state,name)&&!(state&STATE_SYSTEM_SELECTED),"selection follows the tab");
   check(!shown(heroView),"diagram only on Home");
   click(40);
 }
 {
   using namespace sharescreen;
   check(controllerConnection(L"",false,false,false).link==Link::none&&controllerConnection(L"",false,false,false).peer.empty(),"no device");
   check(controllerConnection(L"",true,false,false).peer==WorkspaceUI::pairedDevice,"paired placeholder");
   check(controllerConnection(L"桌機",true,true,false).link==Link::waiting,"connecting");
   check(controllerConnection(L"桌機",true,true,true).link==Link::active,"controlling");
   check(receiverConnection(false,false,"",L"").link==Link::none,"host idle");
   {
      JsonView j(R"({"video":{"error":"nested","sharing":true},"note":"say \"sharing\":true","sharing":false,"receipt":0,"error":"","state":"\u5df2\u9023\u7dda","list":[1,{"a":"]"}],"dual":true})");
      check(!j.flag("sharing")&&j.has("sharing"),"top-level flag only");
      check(j.str("error").empty()&&j.str("video").empty(),"nested error ignored");
      check(j.number("receipt")=="0","number member");
      check(j.str("state")=="已連線","unicode escape");
      check(j.flag("dual"),"member after nested array");
      check(j.str("note")=="say \"sharing\":true","escaped quote");
      check(!JsonView("not json").has("x")&&!JsonView(R"({"x":)").has("x"),"malformed input");
      check(field(R"({"a":"1"})","a")=="1"&&field(R"({"a":"2"})","a")=="2","cached view follows new text");
   }
   check(receiverConnection(false,false,"offering",L"").label==WorkspaceUI::hostWaitCode,"waiting for code");
   check(receiverConnection(false,false,"pending",L"Mac").peer==L"Mac","pairing request");
   check(receiverConnection(true,true,"",L"").link==Link::active,"controlled");
   check(receiverConnection(true,true,"",L"").label==WorkspaceUI::hostActive,"connected, idle input");
   check(receiverConnection(true,true,"",L"",true).label==WorkspaceUI::hostControlling,"input arriving");
   check(stageMark(0,1)==Stage::done&&stageMark(1,1)==Stage::current&&stageMark(2,1)==Stage::pending,"stages");
 }
 DestroyWindow(test);
 printf("ShareScreen workspace errors=%d\n",errors);return errors!=0;
}
