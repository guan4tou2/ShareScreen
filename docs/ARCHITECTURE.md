# ShareScreen 架構

兩端共用 Rust 協定、連線、能力協商與事件驗證。Mac 採 SwiftUI，Windows 採 Win32，各自處理系統權限、選單列或通知區與原生輸入。介面沿用相同功能名稱，依協商結果呈現可用操作。一次執行 `bash scripts/build_all.sh` 產生同版 Mac DMG 與 Windows x64 EXE。

版本演進見 [CHANGELOG.md](../CHANGELOG.md)。已撤回或關於取捨的設計見 [decisions/](decisions/)：

- [0001 Mac 延伸獨立游標速度](decisions/0001-extension-pointer-motion.md)（已撤回）
- [0002 定位與相對事件分離](decisions/0002-cursor-warp-compensation.md)（已撤回）
- [0003 上游專案的重用範圍](decisions/0003-upstream-reuse.md)

文中「已接線」表示程式路徑存在並有自動化測試。實機驗收狀態以 [HARDWARE_ACCEPTANCE.md](HARDWARE_ACCEPTANCE.md) 為準。

## 1. 組件

```mermaid
flowchart LR
  UI[Mac SwiftUI 工作區] --> C[AppState / Session Bridge]
  C --> T[Rust 排列與游標路由]
  C --> D[Mac 虛擬顯示器]
  D --> S[ScreenCaptureKit / VideoToolbox]
  T --> N[mutual TLS 1.3 傳輸]
  S --> N
  N --> W[Windows Agent]
  W --> G[獨立 Guardian / 匿名 Pipe]
  G --> I[SendInput]
  W --> R[接收視窗]
```

| 位置 | 責任 |
|---|---|
| `crates/sharescreen-core` | 拓撲、排列、磁性拖曳、游標路由、reducer、設定、C ABI |
| `crates/sharescreen-protocol` | 有界訊息、版本、序號、monitor／network metadata |
| `crates/sharescreen-session` | TLS、身分、信任、配對、輸入護欄、影像通道、連線診斷、C ABI |
| `crates/sharescreen-macos` | Mac 顯示偵測與權限查詢 |
| `crates/sharescreen-windows` | Win32 管理視窗、接收器、guardian、網路探索、安裝程式 |
| `crates/sharescreen-sim` | loopback 模擬 CLI |
| `apps/macos` | SwiftUI、事件擷取、指標路由、虛擬顯示器、串流、設定 |

共用 Rust 核心不依賴 UI、網路或 OS API。Swift 透過 C ABI 使用核心：排列驗證與拖曳以 JSON 呼叫，回傳字串由對應的 free 函式回收；游標路由使用定型的 `ss_input_router_step`。Windows 的 Rust 程式直接使用同一組 crate。平台 adapter 回報真實的成功或失敗，不用空函式回報成功。

core reducer 仍供模式切換的模擬使用；實際串流交易由 session 的 `VideoHub` 管理，模擬結果不當成平台效果。M1 的 `DisplaySet.mac／latitude／dell` 只保留給舊模擬與相容輸入，原生路徑使用動態排列。

## 2. 顯示模型

- 排列由動態 block 清單組成，合計最多 8 個 surface（`MAX_SURFACES`）。Windows 端回報 1–7 個螢幕。
- 座標使用邏輯單位，最後才映射到平台像素。Windows 螢幕的邏輯尺寸由實體像素與 scale 百分比換算。
- 邊界只對具有正長度共同區段的相鄰矩形有效。路由拒絕空隙與角點。
- Mac 以 NSScreen／Quartz 唯讀建立每個原生 surface。熱插拔、解析度或位置變更會停止控制，等待使用者重新套用排列。
- Windows 螢幕的 `stable_id` 來自 EDID 序號或 device path hash，用於排列與接收目標的重新綁定。重複或無法識別時，不承諾跨插孔穩定。
- 螢幕名稱屬於顯示層（`config.display_names`），不取代已認證的 ID、實體 binding 或幾何。
- 設定檔中的舊欄位 `dell` 只代表「延伸接收候選」，不代表品牌。`receiverMonitor` 與唯一的 `receiverStableID` 決定實際目標；手動選擇保存後不被 inventory 輪詢覆蓋。

排列編輯：

- 磁性拖曳的預覽與提交走同一條 Rust 路徑（`magnetic_drag`）。候選位置必須無碰撞並有共同邊界；放開時優先維持完整連通。
- `ArrangementGaps` 找出相隔不超過 64 個邏輯點且有共同區段的縫隙，提供貼齊入口。修改只影響編輯中的排列，套用後才保存。

## 3. 狀態與復原

- 連線、拓撲與模式切換都帶 session ID、generation 與 request ID。過期的回覆不得修改目前狀態。
- 進入 Mac 延伸需要虛擬顯示器成功、擷取成功、接收端就緒與首幀繪製確認。任一步失敗都回滾。
- 停止與斷線處理是冪等的。順序是先釋放輸入，再恢復本機路由與 Windows 畫面。
- Mac 主 run loop 每 200 ms 查詢 session 狀態並續租；超過 3 秒未續租，Rust watchdog 撤銷 session。這避免介面卡住時 Windows 按鍵長時間維持按住。
- Mac 睡眠、鎖定、解析度變更會停止控制。重連不重播按鍵，不自動恢復控制或 Mac 延伸。
- 輸入停止分成 pause 與 disconnect。系統停用 tap 或前景被接管時只釋放鍵鼠，保留連線與延伸；安全輸入、權限撤銷、幾何變更、傳送失敗與緊急停止走 disconnect。
- Space 切換與 tap 逾時可由 `EventTapRecoveryBudget` 在十秒內最多重啟三次。重啟前先送 release_all 並恢復本機游標。

Windows 端：

- guardian 是獨立程序，只有它擁有按住集合與 SendInput。worker 透過匿名 pipe 與它通訊（每 500 ms 一次 Pulse，失聯 3 秒永久撤銷）。
- session 失效後，Agent 每 500 ms 重試待釋放項目；成功前禁止新 session。Windows 鎖定或安全桌面時不強行注入，解鎖後再重試。
- 沒有全域 ClipCursor。Windows 本機可隨時用 Ctrl+Alt+Escape 或右鍵退出接收視窗。
- 接收視窗無法在期限內關閉時，Agent 嘗試釋放輸入後結束，避免重連到仍被遮住的桌面。

## 4. 傳輸與安全

- 控制／輸入通道是 TCP + mutual TLS 1.3。影像走第二條獨立的 mutual TLS 連線，避免大影格阻塞按鍵釋放。
- 兩端釘選對方的 SHA-256 葉憑證（`PinnedVerifier`），並驗證握手簽章。憑證有效期與 DNS 名稱不是驗證依據；撤銷與重新配對處理輪替。
- Mac 私鑰存在 Keychain，Windows 私鑰由 DPAPI 保護。設定檔只存公開 ID。
- 每個訊息檢查版本、長度、session、單調序號與租約。序號由單一 writer 在真正寫出時分配，心跳不會讓較舊的輸入 frame 被當成重播。
- Agent 對每個 inbound frame 重新檢查撤銷狀態。
- Agent 的 1–8 個明示 listener 共用單一 active slot。TLS 與首個 frame 的握手在最多八個獨立工作中進行；半開連線不阻塞其他已認證連線或關閉流程。
- Agent 只綁定明示 IP，拒絕 wildcard。
- 日誌與診斷不寫入畫面、按鍵內容或配對秘密。

協定細節見 [PROTOCOL.md](PROTOCOL.md)。

## 5. 配對

`sharescreen-session::pairing` 是獨立於輸入與影像 session 的模組。

- Windows 本機啟用後開啟 TCP 53002，有效 120 秒，最多五次已接受連線，各 listener 共用額度，一次只有一個待核准要求。
- 流程：SPAKE2 → HKDF-SHA256（綁定版本、隨機 nonce、雙向 PAKE 訊息）→ 每個方向獨立的 AES-256-GCM 金鑰加密公開憑證 → mutual TLS 1.3 證明私鑰持有 → Windows 本機核准精確的 request token → 交換 commit／complete 並保存雙端釘選。
- 錯碼、偽造、改寫、重播、拒絕、過期與取消都不新增信任。未完成的新信任寫入會回滾，既有釘選不移除。
- 配對 listener 不處理控制、鍵鼠或影像訊息。
- 完整指紋與手動 PEM 交換保留為進階備援。

使用者面向的說明見 [PAIRING.md](PAIRING.md)。

## 6. 輸入路徑

```mermaid
flowchart LR
  Tap[Mac CGEvent tap] --> Router[PointerRouter.step]
  Router --> Core[Rust 排列路由]
  Router --> Ctl[RemoteInputController 執行效果]
  Ctl --> Queue[有界非阻塞佇列]
  Queue --> TLS[mutual TLS 1.3]
  TLS --> Guard[session／generation／monitor 驗證]
  Guard --> Guardian[Guardian SendInput]
```

Mac 端：

- 事件 tap 在主 run loop 上執行，只呼叫有界的 `try_send`。佇列滿載時立即撤銷 session。注入的事件帶標記，不會被再次擷取。
- `PointerRouter.step` 把一筆移動樣本與目前狀態轉成一個決策，不接觸 CGEvent、系統呼叫或時鐘。`RemoteInputController` 只執行效果：接管游標、傳送、定位、失敗時停止。
- 游標在 Mac surface 上時，`NativeSurfaceMapping` 以原生事件位置換算邏輯位置。相對位移只在夾住的邊界使用。
- 跨入另一個 Mac surface 或從 Windows 返回時，程式用 `CGWarpMouseCursorPosition` 定位。`PointerHandoffBarrier` 記下定位完成的單調時間，略過時間戳較早的移動事件；沒有固定冷卻時間。
- Mac 視窗拖曳沿同方向跳過中間的 Windows surface，保持 Mac 擁有權，不對 Windows 注入點擊。
- `RemoteCursorCapture` 在 Windows 擁有輸入時接管前景、解除游標連動並隱藏游標；返回、停止或故障時走同一個復原入口。`ForegroundLease` 在接管前景前暫時隱藏可見的一般視窗，返回時還原。
- `DisplayInventoryGate`：顯示器重配置回呼只增加 revision；事件 tap 在 revision 變更時才重新核對實體螢幕集合、尺寸與虛擬螢幕原點。每 200 ms 的可用性檢查仍強制核對。
- `InputMotionScale` 為 Windows 游標與捲動保存小數餘數。游標倍率 0.5–3×（預設 1.5×），捲動倍率 0.1–1.5×（預設 0.5×）。連續觸控板每 40 點對應 120 個 Windows wheel unit。
- `ContinuousScrollDelivery` 只處理觸控板連續捲動：16 ms 小窗累積，8 ms 計時器發送，最多 64 個待送片段。其他輸入送出前先提交待送捲動。
- 手勢層把單按 Caps／Fn 映射成可保存的 Windows 輸入法快捷鍵。Mac 的 Ctrl＋Option＋Escape 是緊急停止。
- 每個輸入事件目前以 JSON 經 C ABI 交給 session。

已知缺陷：Mac↔Mac 延伸畫面跨越時跳回或卡住（0.6.3 起，0.6.6 待實機）。虛擬螢幕的原生位置與保存的邏輯排列無關，是推測的根因，尚未用資料確認。見 [SPEC_0.7_IMPROVEMENT.md](SPEC_0.7_IMPROVEMENT.md) 的 P0-2 與 R3。

Windows 端：

- 輸入事件帶 Windows 螢幕 ID 與該螢幕的本地實體像素座標。第一次有效 move 之後才允許按鍵、按鈕與捲動；release-all 清除螢幕選取。
- 絕對座標對 virtual desktop（含負原點）正規化到 0..65535。
- 鍵盤通訊使用 Windows virtual-key。注入時把 VK 映射成 Set-1 掃描碼，E0 鍵與依 VK 身分需要的鍵加上延伸旗標；無有效掃描碼時退回 VK。
- 正常返回 Mac 且串流 active 時，Windows 游標停在接收視窗內並由接收視窗隱藏。
- SendInput 受 UIPI 限制；不控制 UAC 與鎖定畫面。

## 7. 影像路徑

Mac 端：

- `VirtualDisplayBridge` 使用固定 VirtualDisplayKit revision 的 private declarations，以 `NSClassFromString` 檢查可用性，建立獨立的 16:9 虛擬顯示器。
- 建立前保存 online display ID 集合與 primary ID。建立後在最多 40 次、每次 50 ms 內等待新螢幕成為 active、非 builtin、非 main。
- 程式請求把新虛擬螢幕放在所有既有螢幕右側 4096 點之外（`DisplayStreamEngine`），只移動新虛擬螢幕。macOS 實際採用的原點由事件 tap 的 inventory 檢查讀回。
- ScreenCaptureKit 只擷取新 display ID，格式 420v／BT.709。Mac 主畫面不作為擷取來源。
- VideoToolbox 自動模式優先使用 HEVC，失敗後嘗試 H.264 低延遲和獨立幀模式。相依幀停用畫面重排序，首幀及每秒固定影格數強制要求關鍵幀。
- `EncodedFrameGate` 只允許兩筆編碼工作。相依幀於編碼前檢查傳送容量，避免丟掉已編碼的參考幀。
- 擷取、編碼與傳送使用生命週期 generation；取消中的啟動與舊回呼不得建立新串流。

傳輸：

- 影像連線必須符合目前控制 session 的 nonce、相同的 peer 葉憑證、stream ID 與一次性 grant。
- 影像使用定長二進位 header（magic `SSVIDEO1`、stream ID、frame ID、長度）加 H.264／HEVC Annex B 或 JPEG。單一影格最多 6 MiB。協定 crate 內的 JSON／base64 `VideoMsg` 型別只供模擬，不是實際傳輸格式。
- 協商 inter 的影格需按序解碼。只有獨立幀模式可覆寫未解碼影格。詳細流程見 [編碼比較](CODEC_BENCHMARK.md)。

Windows 端：

- 接收器在專用執行緒執行 Media Foundation H.264 解碼、NV12→BGRA 轉換與 GDI 繪製。
- 接收視窗在所選螢幕全螢幕。`aspect_fit` 依畫面本身的比例（0.15 起不一定是 16:9）計算置中矩形；軟體路徑的 WM_PAINT 在離屏畫布合成黑邊與影像後單次 BitBlt。
- GPU 路徑（0.15）在接收視窗內建立滿版子視窗，只給 swap chain 使用：兩個緩衝、`FLIP_DISCARD`，系統支援時允許 tearing，呈現不再經過 DWM 額外複製。子視窗對滑鼠回傳 `HTTRANSPARENT`，輸入、隱藏游標與 GDI 仍屬於父視窗。GPU 呈現失敗或裝置遺失時，程式刪除 presenter 並銷毀子視窗，父視窗的 GDI 繪製重新可見。游標圖片以原尺寸繪製時用最近鄰，縮放時用線性內插。
- 首幀確認只在實際 WM_PAINT 成功後發送。
- 接收目標可以是內建、外接或角色未知的螢幕，由使用者明確選擇；兩端共用目標幾何驗證。

交易順序：prepare → ready/grant → video connect → first-paint → commit/ack。prepare 起禁止遠端 Windows 輸入送往被覆蓋的螢幕。只有影像故障時撤銷串流，控制連線可繼續。

協商不到游標圖層時由 Mac 擷取游標。60 fps 與效能數字尚未量測。

## 8. 連接診斷與路徑選擇

- 平台 inventory 與傳輸診斷分開。Mac 用 SystemConfiguration／getifaddrs 唯讀擷取，Windows 用 GetAdaptersAddresses。兩端只回報 OS 觀察，不推算線材品牌或插孔位置，也不按名稱認定 Thunderbolt。
- `network_diagnostics` 能力協商後才使用 LinkPing／LinkPong。Client 每秒送一次 token 並計算 RTT；Server 首次與每 5 秒附帶 inventory（最多 16 介面、每介面 8 個 IP、8 個 listener，JSON 上限 10 KiB）。
- LinkPong 可帶影像統計與 Windows 移動處理統計。這些是分段處理數字，不是端到端延遲。
- LinkProbe 走獨立的 mutual TLS，驗證相同葉憑證指紋，不建立輸入 session，不影響活動中的輸入。
- 自動路徑選擇預設關閉。開啟後只使用已配對對端回報的 IPv4 啟用介面；probe 的來源與目標都由 OS 分類為有線（含有效的 Bridge link-local）時才優先。每 30 秒最多檢查一次；失敗的候選冷卻 30 秒。
- 切換路徑前先停止輸入、虛擬顯示器與串流，再以新的 nonce 重連，只接受相同指紋。復原最多 8 個候選、30 秒。
- 0.15 起復原改為平行探測（Happy Eyeballs）：每輪對所有不同位址同時做唯讀的 LinkProbe（釘選同一葉憑證指紋），有線或 link-local 候選先行，其餘晚 100 ms 開始；最先通過驗證者勝出，其餘探測立即取消，只有勝出的位址才建立 session。整輪無人回應時等 1 秒再跑下一輪。沒有已知指紋時仍逐一嘗試。
- DNS-SD（`_sharescreen._tcp`）只提供未驗證的位址提示，不建立信任。程式不掃描區網，不修改防火牆或 IP 設定。
- GUI Agent 在介面或 IP 變更時撤銷 session 並重建 listener。

使用者面向的說明見 [CONNECTION_DETECTION.md](CONNECTION_DETECTION.md)。

## 9. 介面與日常生命週期

Mac：

- `SetupReadiness` 由配對、連線、已套用且符合目前 inventory 的排列、輔助使用權限、控制租約與影像狀態算出下一步，不儲存「已完成」旗標。缺少螢幕錄製權限不阻擋基本鍵鼠。
- 工作區分為電腦、模式、排列三區。對應的純邏輯（`WorkspaceIssue`、`RecoveryPolicy`、`DisplayPassage`、`LinkOverview`）可單獨測試。
- 連線路徑（`LinkOverview`）只依兩端回報的網路介面類型判斷；0.15 移除 USB／Thunderbolt 連接埠掃描（`HardwareReader`）。
- 睡眠恢復只處理原已配對的連線，受自動連線偏好控制；手動中斷會清除恢復意圖。身分、協定與環境錯誤不重試。

Windows：

- Manager 管理可停止的 network worker；狀態分為 paired／sharing／stopping。
- 管理視窗有概覽、配對、診斷與手動備援分頁，採 DPI awareness。關閉視窗收至通知區；「離開」才停止程序。
- 登入後啟動預設關閉，只對目前使用者有效。

Windows 的程序邊界與安裝交易見 [M4_IMPLEMENTATION.md](M4_IMPLEMENTATION.md)。

## 10. 設定、封裝與安裝

- Mac 設定位於 `~/Library/Application Support/ShareScreen/config-v1.json`，原子寫入；損壞時使用安全預設並保留原檔。
- 根目錄 `VERSION` 是版號唯一來源，Swift plist、Rust、Windows Registry 與 Cargo workspace 共用。
- `scripts/build_all.sh` 依序執行預檢、封裝流程測試、程式測試、畫面比例檢查、Windows 安裝包、Mac App、DMG 與成品一致性核對。它用鎖目錄阻止並行，每階段原子更新 `dist/build-status.json`；只有完成核對才產生 `dist/verification.json` 與 `dist/SHA256SUMS`。
- Windows 版本在 Mac 上以 LLVM-MinGW 與 `x86_64-pc-windows-gnullvm` 交叉建置。原生 MSVC 流程定義在 `.github/workflows/ci.yml`，尚未執行。
- Windows 安裝程式內嵌公開的程式 payload，安裝到目前使用者的 LocalAppData，不提權、不修改防火牆。安裝在獨立執行緒執行既有的交易式安裝；移除保留配對資料與額外檔案。
- Mac 提供含同版 Windows installer 的 DMG。
- 簽章：預設 ad-hoc。`SHARESCREEN_MAC_SIGN_IDENTITY` 搭配 `SHARESCREEN_MAC_SIGN_LOCAL=1` 使用本機自簽身分。正式 Developer ID 公證與 Windows Authenticode 尚未具備。

## 11. 診斷與游標軌跡

- 「複製診斷摘要」只輸出允許清單內的欄位。它不輸出名稱、ID、身分、設定檔或原始錯誤文字；端點只接受數字 IP。RTT 與 inventory 樣本需在 15 秒內。兩端都只寫本機剪貼簿。
- 指標路由統計只有次數與處理耗時，不含座標或按鍵。
- 游標軌跡錄製是「診斷不記錄座標」規則的唯一例外，使用者於 2026-11-26 同意。
  - 預設關閉，每次由使用者手動開始，60 秒或 10,000 筆後停止。
  - 內容：游標位置、位移、螢幕排列、路由決策、定位完成時間。不含鍵碼、文字、視窗標題或畫面。
  - 事件 tap 內只追加記憶體陣列，停止時才寫檔。檔案權限 0600，位於設定資料夾的 traces 子資料夾，不經網路傳送，也不進入診斷摘要。
  - `PointerTraceAnalysis.replay` 用目前的路由重跑軌跡並回報不同的決策；`bounces` 找出跨越後 200 ms 內回到來源螢幕的片段。
  - 事件 tap 與錄製的實機行為尚未驗證。

## 12. 參考資料

- [Apple ScreenCaptureKit](https://developer.apple.com/documentation/screencapturekit)
- [Microsoft SendInput](https://learn.microsoft.com/en-us/windows/win32/api/winuser/nf-winuser-sendinput)
- [Microsoft H.264 decoder](https://learn.microsoft.com/en-us/windows/win32/medfound/h-264-video-decoder)；低延遲屬性使用 [VT_UI4](https://learn.microsoft.com/en-us/windows/win32/medfound/codecapi-avlowlatencymode)
- [Microsoft SetCursor](https://learn.microsoft.com/en-us/windows/win32/api/winuser/nf-winuser-setcursor)

## 13. 延伸畫面的游標（0.8.0）

Mac 延伸模式的游標原本由 ScreenCaptureKit 錄進影像，所以游標的移動受 30 fps 與編解碼延遲限制。0.8.0 改為由接收端繪製：

- 接收端在 stream-ready 宣告 `cursor_overlay`。Mac 收到後把擷取設定的 `showsCursor` 關掉；沒有宣告時維持原行為。兩端版本不同時自動退回舊做法。
- Mac 的 `CursorOverlaySender` 在主執行迴圈以 120 Hz 讀取游標位置。游標在虛擬螢幕內時換算成影像像素並送出；離開時送出一次隱藏。每 6 次輪詢比對一次 `NSCursor.currentSystem` 的圖案，有變化才送出。位置與圖案走既有的控制通道，不經過影像通道。
- Windows 接收器把乾淨的影像合成在畫布上，只有新影格或尺寸改變時才重新合成。游標更新只讓舊位置與新位置兩小塊重畫：先把畫布的該區域複製到暫存表面，混入游標，再貼到視窗；影像區域的貼圖排除游標矩形，游標不會在兩次貼圖之間閃爍。
- 游標訊息只更新狀態並投遞一則合併的視窗訊息，不等待繪圖執行緒。
- 位置換算、縮放、裁切、混色與預設箭頭在 `native/cursor_overlay.hpp`，不含 Windows 標頭，在建置主機上編譯並測試。

限制：應用程式主動隱藏游標（例如打字時）目前不會反映到延伸畫面；游標圖案最大 48×48，更大的會等比例縮小。Windows 端的實際繪製尚未實機驗收。

0.8.3 起接收器有兩個執行緒：解碼執行緒取出最新封包，解碼並轉成 BGRA，在同一次鎖定內把像素與影格編號交出，再投遞一則訊息；視窗執行緒收到訊息後取得像素的所有權並重畫。游標重畫因此不會被解碼擋住。先前兩者都在視窗執行緒上，實測每張影格佔用約 73 ms。

## 0.10.0 角色協商與後續雙向支援

共用的角色運算位於 sharescreen-protocol/src/roles.rs。TCP 發起端只表示連線方向。鍵鼠、影像、文字分別決定，由 sharescreen-session 驗證並送給平台介面。自動恢復僅重建可信連線，不能自動重啟輸入或擷取。協商欄位與相容規則見 [PROTOCOL.md](PROTOCOL.md)。

## 0.11.0 反向鍵鼠

Mac 仍為網路發起端。一次性確認後關閉既有連線，綁定所選憑證指紋並建立只接收輸入的新工作階段。Windows 只有在一般共享程序下才會開啟前景控制視窗。視窗第一次點擊只啟用控制及定位，失焦或 Esc 時先釋放所有按鍵。移動座標映射至 Mac 主螢幕邏輯點，視窗不含影像預覽。

Windows 分享畫面給 Mac 時以 DXGI Desktop Duplication 擷取，GPU 的 video processor 縮放並轉成 NV12，硬體 H.264 編碼器（High Profile）優先，軟體編碼器（Baseline）為備援；Desktop Duplication 不可用時改用 GDI。0.15 起桌面沒有新畫面時不再編碼，每秒仍補編一次，讓無法要求關鍵影格的 Mac 端在解碼失敗後能恢復。

Mac 端由 Rust 校驗工作階段及座標，再交由 Swift 主執行緒套用。連續游標移動可以合併，按鍵和點擊保序，釋放會清空待處理事件。佇列上限 256 筆，滿載中止連線。睡眠、斷線、螢幕尺寸改變、撤銷信任或權限時停止。反向連線不自動重啟。

待開發部分包括 Windows 自動建立獨立延伸顯示器、同平台探索和接收。這些功能尚未宣告為可用能力。

## 0.12.0 同平台角色

Windows manager 的 Outgoing 管理主動配對、信任指紋選取與連線，沿用已取得前景焦點的控制視窗。座標相對於接收端原點所在的螢幕，控制視窗和原接收程序互斥。Mac 的 ReceiverState 透過 ss_host_action 管理選定介面上的配對服務和 AgentServer，由 ReverseInput 在主執行緒消費事件。Grant 綁定指定的已信任身分，在保留工作階段時消耗一次，失敗後需重新允許。接收端不開啟串流或剪貼簿。原有 Mac 主控與 Windows 接收沿用既有協定。

建置更新時以 scripts/build_update.sh 指向前版 App，比對指定簽章要求。此檢查不代表系統已授予權限。

## 0.13.0 裝置與影像設定

Mac 以配對指紋索引 DeviceProfile，保留舊版頂層設定。選取裝置不會建立信任。已連線後斷線時優先嘗試其他可用路徑，暫時排除近期失敗的替代位址，最後重試原位址。重新連線仍要驗證對方身分。

StreamProfile 固定單次串流的大小、編碼和幀率。RateControl 每 0.5 秒取樣（0.15 起；原為每秒），送出加捨棄不足五幀時重置計數。連續兩次（1 秒）丟幀逾 12%、RTT 超過 80 ms、寫入阻塞超過半幀或排隊延遲超過 30 ms，就降低目標至目前值的 75%，最低為初始值的 25%。排隊延遲連續三次各上升 3 ms 以上且超過 12 ms 時，先降至 80%，之後 2 秒內不再因趨勢降速。連續八次（4 秒）良好時增加初始值的 10%，最高回到初始值。編碼器的峰值碼率跟著平均碼率更新。送出端寫出大於 128 KiB 且超過平均影格四倍的影格（多為關鍵影格）時，分成 64 KiB 區塊，在約一個影格時間內送完，每段間隔最多 4 ms；格式不變。這是編碼目標，無法保證網路峰值。

## 0.14.1 控制與傳送

Windows 主控按 F8 時，前景控制視窗收合為 4 像素邊條。進入後由同一視窗接收前景事件，以游標相對中心的位移更新 EdgeRoute。於本機接縫不啟用，按住按鈕時不跨邊界。失焦、停止或退出釋放按鍵。未安裝全域鍵盤鉤子。

附件與文字分開排程，寫入每塊前先處理心跳和控制事件。檔案以複製貼上移動（見下方「複製貼上檔案」）。PNG 另行取得兩端同意。

本機建置前以 archive_release.py 驗證上版兩個安裝檔並保存於 dist/rollback/版本。這是開發環境的重裝備份，不提供網路更新。更新失敗時可手動用同一版的兩個安裝檔復原。

## 0.14.2 啟動及事件處理

Windows 在 backend.prepare_profile 成功並轉為 ready 後起算 8 秒。到期同一輪若已呈現則成功。Mac 只查找新建的虛擬螢幕 ID，最多查詢 6 次、間隔 100 ms。第一張有效獨立影格允許編碼耗時至 2 秒，之後為 150 ms。舊回呼須通過 Mac 的 epoch 與 Rust 的 stream_id 檢查，寫入最新影格與停止共用狀態鎖。

首次逾時的重試預算由一次使用者啟用動作建立。僅對正在啟動的相同已配對端點、螢幕配置及畫質生效，切換、恢復連線或停止時取消。重試沿用加密控制連線，重建虛擬螢幕與串流。Windows 確認呈現後才進入 active。

Mac 的 event tap 繼續使用主執行緒。網路列舉和定期權限檢查在背景執行。手動檢查優先於較早的背景結果。即時診斷改走獨立發布，工作區只因網路路徑、介面清單、報告有效狀態等變更更新。游標在 Windows 或延伸螢幕之外時略過 NSCursor 圖片擷取。慢事件指標只統計有可用時間戳的移動事件，單位為到達回呼前的等待時間。

## 雙向工作區（0.14.6）

- WorkspaceAccess 由 Mac 依本次使用者設定送出。Windows 管理視窗透過既有子程序管道傳送要求，核對當次連線識別及時效後送出 WorkspaceRequest。Mac 只處理最新一筆，重新檢查授權、角色、配對及切換狀態。Windows 模式與 Mac 延伸分別為 1、2。0.14 的 3（請求雙向鍵鼠）仍被接受以免斷線，但直接丟棄。
- 0.15 移除 DeskGrant／DeskEvent／DeskPause 的雙向鍵鼠（藍邊邀請）；連線期間的雙向鍵鼠只用共用游標。協定型別保留：0.14 主控端送 DeskGrant 時，接收端立即回 DeskEvent 結束（7），連線不中斷；DeskPause 與 DeskEvent 直接忽略。
- ModePointer 保存切換前的設備、排列、螢幕識別與邏輯座標。新路由就緒後才還原。虛擬畫面用原生桌面座標，Windows 以螢幕內像素定位。失敗或中斷時丟棄。雙向控制區在模式切換後重建，需在 Windows 再確認。

### 0.14.8 螢幕操作

WorkspaceLayout 僅在授權後送出，包含本次修訂號與替代 ID；Windows 只用它畫「螢幕」頁的唯讀預覽。0.15 起排列只在主控端編輯：0.14 接收端送來的 WorkspaceEdit 仍被接受（連線不中斷），但直接丟棄。

Windows 主控在 Mac 同意後以 GDI 擷取所選螢幕，前後重新核對來源與桌面可用性。優先使用 Media Foundation H.264 1080p30，編碼器不可用時使用 WIC JPEG 1080p24。Mac 分別以 VideoToolbox 和 ImageIO 解碼。

## 對端待機（0.15）

兩端都不再選角色。已配對、未在連線中時，接收端自動待機：Mac 由 `ss_host_action` 的 `standby` 動作綁定所有可用私人位址（最多 8 個），Windows 開啟時已配對就啟動共享程序。

- 核准：Mac 預設「每次詢問」。未核准的已配對裝置先被拒絕並記為待確認要求（30 秒有效），使用者允許後 60 秒內同一台再連入即放行。「已配對直接允許」略過詢問。未配對的裝置一律在信任清單檢查時拒絕。
- 生命週期：工作階段結束後 Mac 回到等待；使用者按停止或中斷後，Mac 只在中斷連線時自動恢復待機，明確停止待機要按「恢復待機」。Windows 主動連線前先停止待機並等待程序結束（最多 4 秒），連線結束後恢復；已有人連入時拒絕主動連線。
- 影像：待機只接收鍵鼠。「連入時也接收畫面」開啟時才開檢視視窗。
- 新裝置的 Windows 修飾鍵預設為共用模式（⌘ 與 Control 都可複製貼上），已儲存的裝置沿用原設定。
- 「連線並控制」只在使用者按下後 15 秒內、排列與權限已就緒時開始控制；自動重連不會觸發。

## 檔案傳輸（0.15）

`sharescreen-session::files` 負責檔案。送出端只在傳送時從磁碟每次讀 6 KiB，編成與 0.14 相同的 `ShareScreen-File/1` 線路格式；接收端逐塊解碼，寫入程序專屬暫存資料夾（0700）內的 0600 檔案。完成的檔案排入 `Attachments` 佇列（最多 8 筆），Windows 由 `WindowsClipboard::receive_file` 接手並以 receipt 確認另存或略過，Mac 透過 `ss_files_json`、`ss_file_take` 操作。關閉共用剪貼簿、斷線或工作階段結束時刪除未另存的檔案。256 MiB 上限只在雙方 Hello 都列出 `large-files` 時使用，否則 16 MiB。

### 複製貼上檔案

`sharescreen-session::paste` 在雙方 Hello 都列出 `file-paste` 且共用剪貼簿開啟時運作，檔案走上面的串流格式，不進待收佇列。

- 複製：Windows agent 在剪貼簿輪詢時讀 CF_HDROP，Mac 讀 NSPasteboard 的 file URL，只送 `ClipboardFiles`（檔名與大小）。對方之後複製了文字、PNG 或檔案，雙方都忘掉較舊的宣告。
- Windows 複製、Mac 貼上：Mac 的事件攔截器在控制期間攔下本機 ⌘V，條件是最後一次複製在 Windows，且 Mac 剪貼簿的 changeCount 從那之後沒變。Mac 送 `FilePasteRequest`，Windows 依序送出檔案，Mac 放進 `paste-<transfer>` 暫存資料夾、寫上剪貼簿，再自己送一次 ⌘V。
- Mac 複製、Windows 貼上：游標在 Windows 時，Mac 攔下送往 Windows 的 Ctrl+V，先推送檔案（`ClipboardFiles` 帶 `push`）。Windows 寫入 CF_HDROP 與 Preferred DropEffect（複製）後回 `FilePasteReady`，Mac 這時才把 Ctrl+V 送出。
- 取消、對方回 `FilePasteFailed`、停止控制或斷線時不送貼上鍵。傳送端在檔案中途停下，接收端丟掉傳到一半的檔案。
- 每次貼上完成，刪除上一次貼上的暫存資料夾；最後一次的保留到下次貼上，因為剪貼簿還指向它；程式結束後留下的暫存資料夾，在之後第一次收檔時，超過一天的就清除。
- Windows 管理視窗依 agent 狀態輸出裡的 `paste_phase`、`paste_title`、`paste_detail`、`paste_fraction`、`paste_transfer` 顯示 `paste_panel.hpp`：主螢幕工作區右下角、置頂、`WS_EX_NOACTIVATE` 且 `MA_NOACTIVATE`，貼上目標不會失去鍵盤。「取消」經 `paste_cancel`（附 transfer，`manager.rs` 先核對最新狀態）送到 agent；失敗時改為「關閉」，只隱藏這次的失敗。
- 取消在 `FilePasteFailed` 帶 `paste::CANCELLED` 為原因，兩端都顯示為 `cancelled`，不顯示為失敗。Windows 依 Mac 要求送出的檔案在最後一個送出後轉為 `delivered`；Mac 推送的檔案等 `FilePasteReady`。
- Windows 本機鍵盤貼上（Windows 主控時）與選單或右鍵貼上尚未提供；選單貼上需要先把檔案放上剪貼簿，與「貼上時才傳送」衝突（2026-12-30 決定先不做）。

## 狀態提示與落點漣漪（0.15）

`StatusHUD` 與 `CursorRipple` 使用 `PassThroughPanel`：無邊框 `nonactivatingPanel`，`canBecomeKey`／`canBecomeMain` 為 false，`ignoresMouseEvents` 為 true，以 `orderFrontRegardless` 顯示，不啟用 App，也不改變事件攔截器收到的事件。漣漪在事件攔截器回呼結束後才排到主執行緒繪製。開啟減少動態效果時不做淡入淡出，也不播放漣漪。
