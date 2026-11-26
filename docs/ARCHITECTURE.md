# ShareScreen 架構

## 組件與責任

```mermaid
flowchart LR
  UI[Mac SwiftUI 選單列] --> C[Session Coordinator]
  C --> T[Rust Topology / Input Router]
  C --> D[Mac Virtual Display Adapter]
  D --> S[ScreenCaptureKit / VideoToolbox]
  T --> N[Authenticated Transport]
  S --> N
  N --> W[Windows Agent]
  W --> G[獨立 Guardian / 匿名 Pipe]
  G --> I[SendInput Adapter]
  W --> R[Receiver / Dell Window]
  W --> H[Lease Watchdog]
```

共用 Rust 核心不依賴 UI、網路或 OS API，採 deterministic reducer 與明確 effect。Mac Swift 透過穩定 C ABI 或版本化本機 IPC 使用核心；實作必須選定一種並記錄。Windows Rust 共用同一個 crate。平台 adapter 回報成功／失敗，不能用空函式回報成功。

目前已選用 C ABI：SwiftUI 以 JSON 呼叫 Rust 的排列驗證／拖曳函式，回傳字串由對應釋放函式回收。M2 同時接通 `ss_input_route_step` 與 `ss_session_*`：原生 CGEvent tap → 邏輯拓撲 → session 非阻塞佇列 → TLS → Windows 輸入護欄 → SendInput。M3 的實際串流交易由 session VideoHub 管理；core reducer 仍供模式切換模擬，不把模擬結果當成平台效果。

Windows adapter 採 Microsoft `windows-sys` 綁定，追蹤成功注入的按下事件；釋放失敗保留待重試項目。鍵盤介面明確接收 Windows virtual-key code，Swift 已提供明確 Mac physical keycode → Windows virtual-key 對照表。顯示器診斷回傳原生像素座標和 DPI，本次輸入使用 GDI ID；M4 額外提供 EDID 序號或 device path hash 的 stable_id。唯一 stable_id 用於排列重新綁定，重複或無法識別時不承諾跨插孔穩定。

0.4.4 的 native key adapter 再把 Windows VK 映射為 Set-1 掃描碼（MapVirtualKeyW／MAPVK_VK_TO_VSC_EX），使用 KEYEVENTF_SCANCODE，E0 加 EXTENDEDKEY；無有效低位元或 E1 特殊序列退回 VK。down/up 及 guardian 的 release_all 共用編碼；通訊仍是 VK，不傳 Mac 專用 Fn。Mac 手勢層把單按 Caps／Fn 映射至可保存的 Windows 快捷鍵，與一般按住修飾鍵分開處理。

## 顯示模型

PhysicalDisplay 表示實體位置、穩定 ID、DPI；Surface 表示 Windows monitor 或 Mac virtual display；Binding 表示目前來源與輸入擁有者。同一個 Dell 在兩模式有不同 Binding。座標使用邏輯單位，最後才映射至平台像素。Windows SendInput absolute 座標對 virtual desktop（含負原點）正規化至 0..65535，使用 VIRTUALDESK；處理 width/height = 1 的除零情況。

邊界只對具有共享區間的相鄰矩形有效；沒有相鄰畫面則 clamp。游標跨入新 surface 時轉移 control lease；切換前釋放按鍵。Mac 模式中 Windows 的 Dell OS monitor 仍存在，但不在可遠端路由的 visible surfaces 中。接收視窗不能回送已由 Mac 捕捉的事件。

Mac 的 RemoteCursorCapture 封裝前景 lease、CGAssociateMouseAndMouseCursorPosition(false) 與平衡的 CGDisplayHideCursor／ShowCursor。原生前景是游標 API 生效的必要條件；進入 Windows 時保存先前程式並接管，重返 Mac 後僅在仍持有前景時恢復。擷取仍讀取 relative delta，凍結的 native location 不參與遠端座標累加。停止／錯誤走同一復原入口；失敗的 attach／show 不清除待復原狀態，下一次 availability check 重試，避免重複 show 改變 hide count。其他 Mac 操作接管前景時，停止輸入租約。

## 狀態機與復原

Disconnected → WindowsActive → PreparingMac → MacActive → RestoringWindows。所有連線／拓撲／切換帶 session ID、generation、request ID；過期 ACK 不得修改當前狀態。進入 MacActive 需要虛擬顯示器成功、capture 成功、接收端就緒及首幀 ACK。任一步失敗產生補償 effects。停止與斷線處理需冪等，先釋放輸入，再恢復本機路由與 Windows 畫面。

Windows guardian 是獨立程序，只有它擁有按住集合及 SendInput；超時可解除游標限制、關閉全螢幕並 SendInput key-up。Mac watchdog 同時恢復事件 tap 放行。不要全域持續 ClipCursor 封鎖使用者的本機接管。OS 鎖定／權限撤銷使遠端輸入停用。

## 傳輸與安全界線

正式環境採 TLS 1.3 reliable control/input channel，視訊獨立通道避免大影格阻塞按鍵釋放。第一版不要求 QUIC；之後依實測決定。配對憑證存 Keychain / Windows credential store，設定檔只存公開 ID。一般配對使用 PAKE、雙端憑證私鑰驗證與 Windows 本機允許後才信任 peer；人工完整指紋僅為進階備援。所有訊息檢查版本、長度、session、單調序號與租約；輸入只允許活躍連線及授權 surface。未完成 TLS/pairing 的程式只能使用 loopback simulation，不能開放網路輸入注入。

協定須涵蓋 Hello、Capabilities、PrepareMode、Ready、Commit、Abort、Heartbeat、Input、ReleaseAll、Error，視訊需有 frame ID、timestamp、codec configuration、keyframe 標記與長度上限。實作範圍與尚未支援的訊息需在 protocol 文件明示。

## 上游重用決策

Display Share 是早期候選 streaming adapter，並非可直接替代整套 Input Router。先固定 revision、檢查 protocol/API 和授權，再整合；目前不假設有既存控制 API。不直接複製 Deskflow 或 Lan Mouse 程式碼。若整合 GPL 原始碼，須保留授權與來源並完成散布條件檢查，不能先宣稱可閉源。

2026-10-12 查核來源：
- [Display Share](https://github.com/nbkdoesntknowcoding/display-share)：Swift sender、Rust/Tauri receiver、H.264；輸入回傳方向原為 Windows → Mac。
- [Lan Mouse](https://github.com/feschber/lan-mouse)：跨平台輸入共享參考。
- [Apple ScreenCaptureKit](https://developer.apple.com/documentation/screencapturekit)：正式擷取框架。
- [Microsoft SendInput](https://learn.microsoft.com/en-us/windows/win32/api/winuser/nf-winuser-sendinput)：UIPI 與注入限制。

## 部署

最終為 Mac `.app` 與 Windows 安裝程式；SwiftUI UI、Rust Windows Agent，M4 選擇原生 Win32 管理視窗與通知區，避免新增 WebView／Tauri 依賴。簽章、公證、自動啟動及自動更新需獨立驗證；development build 不等於可散布安裝包。

## M2 執行鏈與邊界

```mermaid
flowchart LR
  Tap[Mac CGEvent tap] --> Route[Rust 邏輯排列／游標路由]
  Route --> Queue[有界非阻塞佇列]
  Queue --> Writer[單一 writer 分配序號]
  Writer --> TLS[mutual TLS 1.3]
  TLS --> Guard[session／generation／monitor 驗證]
  Guard --> Input[Windows SendInput]
  Watch[心跳／鎖定／螢幕異動] --> Stop[撤銷 session 與釋放輸入]
  Stop --> Input
```

Swift 在主 run loop 管理 C handle；回傳字串分別以 core／session 對應的 free 函式回收。event tap 只呼叫 bounded `try_send`，隊列滿載立即撤銷 session；目前的遠端事件不轉送給本機。傳輸序號在真正寫出時由單一 writer 分配，避免心跳插隊造成較舊的輸入 frame 被當作重播。

兩端交換公開憑證並人工核對 SHA-256，TLS 驗證 peer 葉憑證與 CertificateVerify 簽章；Mac 私鑰走 Keychain、Windows 走 DPAPI。憑證有效期／DNS 名稱不是此手動釘選模型的驗證依據；撤銷與重配對處理輪替。Agent 每個 inbound frame 重新檢查撤銷狀態，新增信任亦在下次握手載入。

Windows CLI 明確分為 init、trust、revoke、displays、serve。serve 只綁定指定 IP，拒絕 wildcard；未完成雙端信任不接受輸入。monitor 事件使用當前 Windows device name，座標為該 monitor 本地實體像素；第一次有效 move 才允許 key／button／scroll，release-all 清除選取狀態。

Windows Agent 追蹤成功注入的按住集合。session 失效後 Agent 每 500ms 重試待釋放項目，在成功前禁止新 session；重試由 server 擁有，避免舊 session 的重試釋放新 session 按鍵。Windows 鎖定或安全桌面時不強行注入；解鎖後再重試。正常停止的輸入釋放最多重試 3 秒並回報仍待釋放項目。M4 的獨立 guardian 接管成功注入的按住集合，父程序退出後仍重試釋放；Windows 原生結果仍需實測。

M2 是一個 Mac 主畫面與至多兩個 Windows 顯示器；Windows 解析度／DPI／拔插異動撤銷 session，GUI worker 會先撤銷並重新偵測；CLI serve 需重啟。Mac 睡眠、鎖定、解析度異動會停止控制。這些為已接線的行為，原生實機效果需依 HARDWARE_ACCEPTANCE.md 驗證。

Mac 主 run loop 每 200ms 查詢 session 狀態並續租本機操作迴圈；超過 3 秒未續租，Rust watchdog 撤銷 session。這避免 Swift UI 卡住時，背景 TLS 心跳仍持續而導致 Windows 按鍵長時間維持按住。timer 放在 common run-loop modes，正常開啟選單不會停止續租。

## M3 實際影像路徑

Mac 的 VirtualDisplayBridge 只使用固定 [VirtualDisplayKit revision](https://github.com/xocialize/VirtualDisplayKit/tree/32227f2ccdbc982f8568dcee33ead2878a9698a6) 的 private declarations。透過 NSClassFromString 檢查可用性，建立自己的獨立 1080p 虛擬顯示器；只對新 display 設定延伸與暫時位置，不強連結不存在的 private class。ScreenCaptureKit 只篩選新 display ID，VideoToolbox 編為 H.264 Baseline、BT.709、30fps，每幀帶 SPS/PPS/IDR。Mac 主畫面不作為擷取來源。

控制與影像是兩條獨立 mutual TLS 連線，同一指定 listener 接收。影像連線必須符合當前控制 session nonce、相同 peer 葉憑證、stream ID 與一次性 grant。控制 seq 與 video frame ID 分開；影像不得消耗控制序號。Frame 最多 6MiB、定長 header、固定讀寫期限；兩端只保留最新獨立 IDR，避免舊畫面累積與丟棄參照影格。

Windows VideoBackend 的真實 adapter 使用 Media Foundation，模擬 adapter 用於 TLS 整合測試。只接受已確認為外接的 1920×1080 target，內建面板或角色未知時拒絕。QueryDisplayConfig 提供 friendly name／內建與外接分類；每個輸入只檢查較輕的 geometry，watchdog 定期比較完整 inventory。M4 使用 stable_id 保存實體 binding；沒有可用序號時 path fallback 不保證跨插孔。

Native receiver 在專用 thread 執行 H.264 decoder 與 GDI 繪製，NV12 轉 BGRA；pixel storage 由該 thread 擁有，GDI 呼叫不持有網路／狀態 lock。[Microsoft H.264 decoder](https://learn.microsoft.com/en-us/windows/win32/medfound/h-264-video-decoder) 的低延遲屬性必須使用 [VT_UI4](https://learn.microsoft.com/en-us/windows/win32/medfound/codecapi-avlowlatencymode)，不能套用 encoder 的 VT_BOOL。首幀 ACK 只在實際 WM_PAINT 成功後發送，並以 output sample timestamp 回推真實 frame ID。

交易為 prepare → ready/grant → video connect → first-paint → commit/ack。prepare 起禁止遠端 Windows input 送往被覆蓋的 target；Mac 的該實體方塊改綁自己的 virtual display，Latitude input 才送給 Windows。兩種模式沿用保存排列。Mac 視窗拖曳沿同方向跳過中間 Windows surface，保持 Mac ownership，不注入 Windows 點擊。

只有影像故障時撤銷串流，控制連線可繼續；整個 session 失效則先釋放輸入，再關閉 receiver。receiver 無法在期限內關閉時標記 fatal，Agent 嘗試釋放輸入後結束，避免重連到仍被遮住的桌面。Windows 本機 Ctrl+Alt+Escape／右鍵可退出 receiver，沒有全域 ClipCursor。舊 stream 回覆與取消後到達的 frame 不得復活新交易。

Mac 的 capture、encoder 和 sender 使用生命週期 generation；取消中的 async start 與舊 callback 不得建立新 stream。VideoSender 持有獨立 Rust Arc，encoder thread 不借用可能已 free 的 Swift session handle。錄影與輔助使用權限仍由使用者授予，未經實機驗收不得宣稱原生影像／輸入已成功。

## 連接狀態與已配對路徑選擇

平台 inventory 與 transport diagnostics 分開：Swift 用 SystemConfiguration/getifaddrs 唯讀擷取；Windows 用 GetAdaptersAddresses。兩者只回報 OS 觀察，不推算線材品牌、插孔位置或按名稱認定 Thunderbolt。顯示器 connector 直接由既有 QueryDisplayConfig helper 回報。平台型別／IP 清單與本機路由候選為資料，session 持有實際 TCP local/peer endpoints，不能拿預設網路介面替代目前 socket。

Hello 的 network_diagnostics 與 Capabilities 同名能力預設 false；兩端協商後才用 LinkPing/LinkPong。Client writer 每秒送一次 token，在本機單調時鐘記下時間，匹配的 Pong 計算 RTT；過期／重複 token 不更新數值或 inventory。Server 首次及每 5 秒在 Pong 附帶 inventory，最多 16 介面、8 IP/介面、8 listeners，JSON inventory 上限 10KiB，總 control frame 仍 16KiB。列表只包含實際開放的 listener，未知／舊版資料保持 nil，不因此宣稱可達。影像 write 成功後統計 payload，按 100ms bucket 保留兩秒。

Agent 的 1..8 個明示 listener 共享單一 active slot、backend、trust 與 VideoHub。額外 LinkProbe 走獨立 mutual TLS，驗證獨立 nonce/seq 與相同 leaf 指紋，不發 Hello、不建立輸入 session、不釋放或修改 active 輸入。Client 只 probe 最近 60 秒由原 peer 回報的 listener；timeout 3 秒；不同的已受信任 peer 也拒絕。FFI probe handle 由 main loop 擁有，task 持獨立 Arc；free abort task，probe 不延長 input lease。

App 路徑政策使用已配對 report 的 IPv4 啟用介面，只有 probe 來源與目標都由 OS 分類為有線時才自動優先。每 30 秒最多檢查一次，失敗候選冷卻 30 秒。切換先停止輸入／虛擬顯示器／串流，關閉舊 session；等待 500ms 後以新的 nonce 重連，同一指紋才可接受。復原最多 8 個候選／30 秒，不自動恢復鍵鼠或 Mac 模式；手動 disconnect、緊急停止及睡眠取消待處理 probe/recovery。新介面與新 IP 不自動加開 listener，首次 IP 仍手動。資料與政策測試跨過相同的介面，不用假 native adapter 回報成功。

## M4 日常生命週期

Manager 管理可停止的 network worker；guardian 擁有輸入租約並驗證父程序／匿名 pipe。Windows GUI 使用者選擇啟動、停止、配對與登入後啟動；安裝只對目前使用者有效。新的 network inventory 使既有 session 撤銷後重建 listener，DNS-SD 只提供未驗證提示，再用僅釘選原已配對 leaf 的 probe 核對。Mac 持久保存 binding、peer、最近地址及自動選擇選項，不自動恢復輸入／模式。完整程序邊界、安裝交易與 fallback 見 [M4_IMPLEMENTATION.md](M4_IMPLEMENTATION.md)。

## 0.4 配對碼模組

sharescreen-session::pairing 是獨立於輸入／影像 session 的 bootstrap 模組。只在 Windows 本機啟用 120 秒、最多八個已知本機 IPv4 listener（53002），跨 listener 共用五次嘗試額度與唯一 pending request。Mac 透過可取消的 C ABI handle 查詢進度；沒有網路等待／join 在 main loop 上執行。

SPAKE2 → HKDF-SHA256（綁定 version、random nonce、雙向 PAKE 訊息）→ 每個方向獨立 AES-256-GCM 金鑰，僅各加密一次公開憑證 → 原有 PinnedVerifier mutual TLS 1.3 證明私鑰持有 → Windows 本機核准精確 request token → 交換 commit／complete 並保存雙端釘選。此 listener 不處理控制、鍵鼠或影像訊息；探索只提供未驗證提示。錯碼、偽造、改寫、重播、拒絕、過期和取消失敗時不新增信任。新信任的未完成寫入會回滾，已有釘選不移除；分散式 commit 的極端斷線限制見 PAIRING.md。

Windows manager 與 Mac SwiftUI 使用同一核心；Windows 普通視圖為配對碼，Mac 已配對視圖為直接連線；完整指紋／手動 PEM 只放進階。既有 Keychain／DPAPI 身分不重建，日常連線／撤銷／影像協定不降級。


## 0.5 安裝與使用引導

SetupReadiness 由配對、連線、已套用且符合當前 inventory 的排列、實際 AX 權限、控制租約與視訊狀態產生下一步；不儲存「已完成」旗標，也不以畫面擷取權限阻擋基本鍵鼠。ConnectionView 每兩秒與 App 回到前景時只做非提示式 preflight，設定入口由使用者明確開啟。單一外接螢幕由經 TLS 回報且 is_internal=false 的 inventory 選作候選，啟用串流仍明確操作。

Windows status 提供 paired／sharing／stopping；sharing 依 supervised worker 的實際存活，準備中不宣稱 listener 已就緒。manager.cpp 將概覽、配對、診斷與手動備援分頁，保留目前要求 token 供批准，日常介面不顯示完整指紋。視窗採 DPI awareness，WM_DPICHANGED 更新字型與位置，縮放仍需 Windows 實測。

安裝 UI 使用獨立 Win32 thread 呼叫既有 transaction installer，PostMessage 回 UI 主執行緒；忙碌期間鎖住操作與正常關閉，結果訊息在失敗時保留。未建立假百分比，未殺掉既有 ShareScreen。setup --uninstall 只引導移除；正常安裝的移除仍是次要操作並需確認。launch 僅使用已安裝目錄的 Agent 檔案，參數不經 shell。Mac package 在 Windows 包完成後收錄同版 installer，再製作可拖入 Applications 的磁碟映像；穩定簽章可用既有 identity 指定，未提供正式公證。


0.5 原生路徑使用動態 ArrangeLayout.blocks 與 route_step，合計 MAX_SURFACES=8；M1 DisplaySet.mac／latitude／dell 保留為舊模擬與相容輸入，不作原生多螢幕清單。NativeDisplay 以 NSScreen／Quartz 唯讀建立每個 Mac 原生 surface，獨立 UUID 名稱 key，路由維護主畫面與所有原生 CGRect。接管與事件可用性檢查比對實體顯示器集合、尺寸／位置，熱插拔停止並等待重新套用。Windows service 接受 1..7 個 monitor；單一筆電內建面板與桌機皆不依品牌識別。

Legacy JSON `dell` 僅代表一個延伸接收候選，不將所有外接螢幕標為 Dell。receiverMonitor／唯一 receiverStableID 決定實際目標，手動選擇保存後不被 inventory polling 覆蓋。Session 雙端共用 target geometry validation，接受內建或未知角色；1080p H.264 編碼／解碼不變，Windows 原生視窗依所選 monitor 的實際尺寸全螢幕，WM_PAINT 在重用的離屏畫布完成黑邊與影像，以共用純函式 aspect_fit 計算置中矩形，使用 StretchDIBits 保持 16:9 比例，最後單次 BitBlt 呈現；int64 比較與整數尺寸涵蓋直立、超寬及極小視窗。一次一個 stream，target native resolution 與 encoded resolution 分離，不宣稱原生 4K。游標仍由 Mac 擷取進影像，與畫面一起縮放；來源座標和原有實體螢幕輸入路由未變更，非 16:9 的跨螢幕進出仍需實機驗收。

磁性拖曳使用 Rust `magnetic_drag` 的純預覽與提交同一路徑；Swift 只換算介面點半徑，不變更 baseline。候選需無碰撞與共享正長度邊界；drop 優先完全連通，已合法的橋接配置不能被移動成斷開。名稱屬顯示層／獨立 config.display_names，不代替 authenticated ID、實體 binding 或幾何。

## 0.5.1 診斷與一致封裝

Mac DiagnosticSummary 與 Windows diagnostics::summary 只輸出明確允許的欄位；不序列化 AppState、status JSON、身分或設定檔。名稱與 ID 不輸出，端點只接受數字 IP，IPv6 zone 去除；未知文字只映射固定錯誤分類。Mac 斷線不使用舊 Windows 螢幕／網路資料，RTT 與 inventory 樣本需在 15 秒內。Windows 以 worker.try_wait 與停止要求判斷程序狀態，報告超過 15 秒即未知；複製失敗保留明確訊息，不回報成功。兩端都只寫本機剪貼簿。

根目錄 VERSION 是打包版號唯一來源，Swift plist、Rust env 與原生 Windows Registry DisplayVersion 共用；Windows VERSION.txt 同時進入 ZIP、installer payload、App 與 DMG。build_all 以鎖目錄阻止並行，一取得鎖即清除舊 verification.json；每階段原子更新 build-status.json，只有完成成品核對才標為 complete。EXIT trap 保留非零退出碼與失敗階段，釋放自己的鎖；強制終止留下的鎖不自動刪除。隔離測試涵蓋並行拒絕、環境／中途失敗與成功順序，不呼叫實際安裝或憑證存取。

## 0.5.2 新虛擬螢幕註冊

建立前保存 online display ID 集合及 primary ID，bridge 傳回的 ID 不可為零或屬原有集合。start 以 epoch／ID 防止舊 lifetime 接受遲到結果，在最多 40 次／50 ms 間隔內等 active inventory、active flag、非 builtin 與非 main 條件一起滿足；不在 create 的同步階段以尚未就緒的 metadata 拒絕新 ID。安置仍只移動新虛擬螢幕；primary 異動時取消。建立 SCContentFilter 前再核對 lifetime、身分、primary、非鏡像條件。狀態不符不擷取，錯誤包括顯示器狀態供實機定位；診斷摘要仍只映射概略分類。wait helper 可注入觀察、延遲與取消，測試不呼叫真實 capture。

## 0.5.3 文字影像壓縮

獨立 IDR 設計仍用於最新影格丟棄與快速恢復；平均位元率目標由 12 提高至 48 Mbps，Baseline 改成 H.264 High，30 fps 與固定 1080p 不變。High 仍是 Windows Media Foundation 支援的 4:2:0 profile；不宣稱彩色細字無損。捕獲的 CVPixelBuffer 尺寸必須與 encoder 一致，異常停止。平均目標不是硬流量上限；最新影格及 6 MiB 單包上限保留，Wi-Fi 負載須實測。

## 0.5.4 有界編碼與效能量測

發行包由 swift build -c release 產生，debug 路徑不再用於 App 封裝。擷取使用 420v／BT.709，與硬體 H.264／Windows NV12 解碼一致，減少 BGRA→NV12 轉換；VideoToolbox 啟用低延遲 rate control。EncodedFrameGate 只允許兩張 pending，不持有影像，單調 token 與 epoch 避免重置後舊回覆使用新 credit；每個 callback 不論成功／丟棄都移除 credit，超過 150 ms 不傳送。最近兩秒的純數值事件有 240 筆上限，沒有影像或輸入內容。

本機控制快照仍每 200 ms 檢查安全狀態，網路／影像診斷的 UI 發布限制為每秒，未將安全檢查降頻。既有 LinkPong 加可省略 video_stats；舊欄位缺少仍可解析，舊接收端不提供統計。數字需合理範圍且匹配 pending probe 才保存，三秒過期；UI 另核對 active stream ID，避免上一次接收器數字。Windows counter 鎖僅更新／讀取數字，不跨解碼或 GDI；WM_PAINT 僅新 painted_id 計算顯示影格，額外重畫不灌水。frame timing 是分段處理均值，非端到端延遲，不能將 Mbps 當最高頻寬。

## 0.5.5 原生與邏輯游標邊界

NativeSurfaceMapping.source 對有限座標先保留上一原生 surface 的一點邊緣，否則用確實包含座標的原生画面或有限 fringe；不將遠離來源的座標吸到任何畫面。logicalPoint 在換算前夾入原生 0..width-1／height-1，換算後仍位於原邏輯 block，不讓外側邊界成為錯誤的 from surface。跨邊界 delta 依原生／邏輯尺寸比例換算，維持方向、至少一點且至多 100000；既有 Core CursorMover 共用 span 判斷不變。Mac 視窗拖曳捷徑明確要求 leftMouseDragged 與 held 狀態，普通 mouseMoved 不能被殘留 button state 當作跳過 Windows。

原生 tap 提供計數而非輸入內容，更新於主執行緒，每次 start 清零、stop 保留，UI 每秒發布。停止／前景租約、guard 与 fail-closed 邏輯保留。需要原生實測確定 CGPoint 邊界情形是否為使用者問題根因，不能單凭 helper 行為推論全部已修复。

## 0.5.8 排列縫隙與輸入調整

`ArrangementGaps` 只計算近距離、具有垂直／水平共同區段的間隙，顯示友善名稱與貼齊入口；修改仍交由 Rust magnetic preview／geometry 驗證，成功只變 working，套用才更新 baseline／儲存。Rust 第二軸候選加入面向邊緣，優先增加真正接觸，保留原有 anchor 接觸與完整連通。

`InputTuning` 對 pointer_gain／scroll_gain 做有限值與範圍檢查，舊 v1 設定缺值載入建議值。`InputMotionScale` 為每軸保存小數餘數：remote 期間先放大邏輯 delta 再走既有 typed router；連續捲動採 CGEvent point delta、每 40 點對應 120 Windows wheel units，離散滾輪一格 120，再乘捲動增益。輸出有界；啟停與 ownership 切換清除餘數。僅 Mac 端換算，沿用既有受驗證的 scroll／move 協定與 Windows 0.5.7，不改系統輸入設定或安全護欄。

## 0.6.0 恢復與工作區

Agent listener 將 TLS／首個 frame 握手放入最多八個 JoinSet task；supervisor tick、其他已認證連線與 shutdown 不受半開 socket 阻塞。只有 mutual TLS 及動態 trust 通過後才保留唯一 active slot，保留 single session／release guard；slot 不跨網路 await 持鎖。停止 abort pending 並釋放 active，不新增輸入授權。Hello app_version 共用 VERSION，status 暴露 bounded peer_app_version。

Mac 保留明確的睡眠恢復意圖，受既有自動連線偏好控制，手動中斷清除；暫時錯誤有限重試，身分／協定／backend／environment 拒絕不重試。恢復只核對未變更的保存幾何並準備繼續按鈕。WorkspaceGuidance／DisplayPassage／LinkOverview 為可測純邏輯；HardwareReader 在背景有界讀取 OS，UI 僅接收 allowlist。原始狀態留在診斷，主畫面呈現對應動作。


## 0.6.1 輸入停止與連續事件

RemoteInputController 的停止明確帶 pause／disconnect。一般系統停用 tap 或前景接管只釋放鍵鼠，保留 session／Mac 延伸；安全輸入、權限撤銷、幾何變更、傳送失敗與緊急退出仍以既有安全路徑停止。AppState 控制生命週期編號使舊的排程 teardown 不影響新控制生命週期。Space 通知與 tap timeout 只能在 AX 有效、非安全輸入下有限重啟（十秒最多三次），遠端狀態先 release_all／恢復本機游標並置於主畫面內側，不自動保留按住狀態。

ContinuousScrollDelivery 只處理觸控板連續位移，以 16 ms 小窗累積、8 ms common-mode timer 發送，最多 64 個待送片段；單次輸出最多 12,000 單位，保留餘量。離散滾輪、按鍵與點擊不增加平滑等待，其他輸入前先提交待送捲動，stop／交接／改倍率清除緩衝。連續事件零像素就是零位移，不轉為粗行數。這是輸入節奏整形，不改寫 Windows OS 滾輪設定或保證所有目標 App 的逐像素動畫。Win → Mac 先 warp 再吞掉同一筆跨界移動，Mac 原生拖曳仍保留原路徑。診斷只新增 tap 復原次數，不記錄座標、按鍵內容或事件歷程。


## 0.6.2 返程時間界線與螢幕 revision

PointerHandoffBarrier 在 Win → Mac warp 成功後，使用 DispatchTime 的單調奈秒時鐘記下交接完成界線；CGEvent.timestamp 小於等於界線的移動事件略過，不讓 disassociated 期間的舊 location 覆寫新位置。沒有固定冷卻時間，時間戳為零不推定舊事件，重新啟動／停止清除；緊急停止檢查優先於過濾。空 CGEvent(source:nil) 實測 timestamp 為零，不能當作目前時間，已以真實單調時鐘回歸測試防止誤用。

DisplayInventoryGate 在 CoreGraphics 重配置回呼只以鎖保護 revision 計數，不在回呼中呼叫 UI 或查詢系統。事件 tap 在 dirty 時重新核對實體集合、尺寸及虛擬原點；穩定事件免逐次 CG 查詢。既有 200 ms availability 仍強制核對，通知註冊失敗則每事件重查；讀取中 revision 再變更不核可舊快照。AppState 版本及權限同值不再重複發 objectWillChange。新增 Mac 事件耗時／成功返回／舊移動彙總；它們不含輸入內容、座標或事件歷程，也不能代替實機觀察。

## 0.6.3 前景呈現與虛擬畫面速度

ForegroundLease 在 activate 前暫時 orderOut 可見、未縮小、normal level 的 titled 視窗；返回時 orderBack 還原，先前隱藏／縮小視窗不處理，willClose 觀察防止重開已關閉視窗。只有仍持有前景才 activate 原 App，失敗立即還原，與 CoreGraphics 游標 hide／associate 租約保持平衡。

extension_pointer_gain 是相容舊 v1 的可選欄位，有限值 0.5–3，缺值 1.5；與 Windows pointer_gain、scroll_gain 分開。只有活動虛擬 Mac surface 使用 ExtensionPointerMotion 相對位移累積，依 native／logical 比例保留小數，走原有 Rust 路由並將原生游標與目前事件位置對齊。實體 Mac 維持原路徑；交接／停止／Space／倍率變更清除餘數。虛擬→實體交接延續時間戳舊事件過濾，不以固定冷卻阻擋新移動。拖曳只在實際出界時尋找其他 Mac surface，內部移動不跳窗；沒有可用目標時夾入原邊界。

## 0.6.4 定位與相對事件分離

CursorWarpCompensation 在定位前讀取原生實際位置，成功定位後記錄單調時鐘與差值，最多 128 筆暫存；失效／過量停止控制，不保存座標紀錄。處理移動時只扣除 timestamp 更早的定位，順序消耗且只用一次；先補償再執行返程舊事件過濾，避免被過濾事件的定位差值污染之後的新事件。修正路由用 delta 與傳給 Mac App 的 CGEvent delta，位置仍依既有路由設定，倍率與前景租約不變。stop／start 清除暫存，診斷只保留補償次數。

調查依據：[SDL Cocoa 滑鼠處理](https://github.com/libsdl-org/SDL/blob/main/src/video/cocoa/SDL_cocoamouse.m) 明確處理 warp 被計入下一筆 delta；這支持本輪缺口假設，並非本機 CGEvent 已量測證明。實作獨立設計時間排序補償，未匯入 SDL 程式碼。

## 0.6.6 撤回原生事件的相對重算

使用者驗收否定0.6.4／0.6.5定位回饋假設。已刪除CursorWarpCompensation與ExtensionPointerMotion及只證明該假設的測試；不再以SDL的NSEvent例子推定CGEvent一定帶warp echo。固定扣除差值會在小raw delta下生成巨大反向移動，持續warp也重寫原生追蹤。

Mac所有surface回到NativeSurfaceMapping的原生位置映射，relative只在實際邊界使用；保留Windows獨立速度。PointerHandoffBarrier.positionedNow在每次Mac定位後觸發，涵蓋Mac↔Mac及Windows→Mac；普通mouseMoved完成定位後consume，drag仍pass修正location，不修改相對事件欄位。legacy extension_pointer_gain僅保存在StoredConfigV1，AppState與UI不再宣稱其可生效。

新增實際上方Dell／左側Windows幾何與原生origin1800／5896的回歸，同時使用小delta與warp-like大delta，確認內部移動依native point、不放大重算；舊位置會移錯的反例交由時間界線擋住。原生速度的實際手感仍待雙機，不把原DPI需求標完成。

## 0.7.1 純指標路由與游標軌跡錄製

`PointerRouter.step` 把一筆移動樣本與目前狀態轉成一個決策，不接觸 CGEvent、系統呼叫或時鐘。`RemoteInputController` 只負責執行決策的效果：接管游標、傳送、定位與失敗時停止。路由行為與 0.6.6 相同；本次只搬移，不修改判斷。

游標軌跡錄製是先前「診斷不記錄座標」規則的唯一例外，使用者於 2026-11-26 同意。錄製預設關閉，每次由使用者手動開始，60 秒或 10,000 筆後停止。內容為游標位置、位移、螢幕排列、路由決策與定位完成時間；不含鍵碼、文字、視窗標題或畫面。事件 tap 內只追加記憶體陣列，停止時才寫檔。檔案權限 0600，位於設定資料夾的 traces 子資料夾，不經網路傳送，也不進入診斷摘要。

`PointerTraceAnalysis.replay` 用目前的路由重跑軌跡並回報與錄製不同的決策；`bounces` 找出跨越後 200 ms 內回到來源螢幕的片段。放進 `Tests/ShareScreenAppTests/Fixtures/pointer-traces` 的軌跡會成為回歸測試。事件 tap 與錄製的實機行為尚未驗證。
