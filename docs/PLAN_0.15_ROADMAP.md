# ShareScreen 0.15 全面改善與重構規劃書

狀態：待執行（建立於 2026-12-29，基線版本 `0.14.10`）
目標：供開發者與執行代理（Claude Code）按 Phase 與 Task 依序完成架構重構、影像編碼與延遲優化、功能收斂、以及 macOS／Windows 雙端前端升級。

---

## 0. 給執行代理（Claude）的作業守則

在開始任何 Task 前，必須遵守 `CLAUDE.md` 與以下執行規則：

1. **嚴格遵守紅線**：
   - **輸入安全**：停止、斷線、鎖定或逾時時，先釋放按住的鍵鼠再恢復本機路由；Windows 只有 guardian 能呼叫 `SendInput`。
   - **控制需要同意**：未配對裝置不得送入輸入；重連不重播按鍵。
   - **失敗要回報**：平台 adapter 不得以空函式回報成功；C ABI 匯出函式必須攔截 panic（見 `docs/decisions/0004-ffi-panic-policy.md`）。
   - **協定相容**：修改 `crates/sharescreen-protocol` 時，確保舊版對端仍能連線或收到明確拒絕原因。
   - **不代替使用者操作實機**：不得自行安裝、啟動 App、開始控制或執行 `scripts/dual/`；需要實機驗證時列出步驟並等待使用者確認。
   - **發版要授權**：commit message 不可包含 `[preview]`，不可推送 `v*-dev` 標籤。
   - **無付費簽章前提**：本專案不依賴 Apple Developer ID 或 Windows Authenticode 商業憑證；分發與建置驗證以 `dist/SHA256SUMS`、`dist/verification.json` 與 macOS 本機自簽身分（`scripts/make_dev_identity.sh`）為準。
2. **單一 Task 獨立驗證與提交**：
   - 每完成一個 Task，必須執行對應的自動化檢查（Rust：`cargo test --workspace --exclude sharescreen-macos` / `cargo clippy`；Mac：`swift test`、`swift-format`；跨端 UI token：`python3 scripts/workspace_ui.py`；或整體 `bash scripts/verify.sh`）。
   - 每完成一個 Phase，更新本文件第 1 節的勾選狀態與 `CHANGELOG.md` 的「未發佈」區塊（沒有實機確認者一律註明「尚未實機驗收」）。
3. **遇到阻塞時的處理**：
   - 若某 Task 需要實機數據（例如編碼延遲量測、雙機驗收），先完成程式與單元／整合測試並標記為「已建置驗證，待實機」，繼續下一個不依賴該數據的 Task，最後在 Phase 6 一次彙整待實機清單給使用者。
4. **產品設計硬性原則（自動化優先 × 極簡畫面）**：
   - **能自動就不煩使用者**：已配對裝置預設自動探索與有線優先、依線路與硬體自動選最佳畫質與無縫降級、已知 `stable_id` 螢幕自動套用既有排列、拖曳放開自動無縫吸附、偵測對端 OS 自動套用直覺修飾鍵（`⌘C/V` 與 `Ctrl+C/V` 皆可用）；但**首次配對、反向授權、睡眠／鎖定／緊急停止後恢復控制**維持強制手動確認。
   - **極簡文案 4 原則（刪減約 70% 常駐文字）**：
     1. 每個控制項只留短標題（≤ 8 字）＋ 最多一句白話副標（≤ 18 字），不在主畫面寫免責條款式長段落。
     2. 技術上限與硬體限制（如 `256 KiB`、`4 MiB`、`8192 px`、最多 8 螢幕、埠號說明）平常隱藏，改收進 `?` Tooltip 或超限／錯誤時才顯示。
     3. 用視覺圖例取代長句教學（例如畫布角落 `可跨越邊界` 圖例取代兩行說明）。
     4. 移除「請到別頁變更」導引廢話，改放直接動作或歸位到正確頁面。

---

## 1. 執行總進度表

- [ ] **Phase 0：減法清理（先瘦身再重構；完整保留 Mac↔Win、Mac↔Mac、Win↔Win 跨屏鍵鼠）**
  - [x] Task 0.1：移除舊版 0.11.0 斷線反向鍵鼠（`reverseRequested`）與 `clipboardOnly`／`textSession` 僅剪貼簿模式（已建置驗證，待實機）
  - [x] Task 0.2：合併雙向鍵鼠為單一「共用游標（`sharedPeerInput`）」方案，移除重疊的 `DeskGrant` 邀請視窗與多餘藍邊分支（保留同平台 Mac↔Mac、Win↔Win）（已建置驗證，待實機）
  - [x] Task 0.3：移除 Windows 端排列編輯提議（`layout_editor.hpp`）、手動 `.pem`/64 碼指紋 UI 與前台「H.264 獨立幀」手動選項（已建置驗證，待實機）
  - [x] Task 0.4：移除 USB/Thunderbolt 硬體埠掃描（`HardwareConnections`）、手動「傳送剪貼簿 PNG」按鈕、以及 Mac 遠端推送 Windows 更新（`peerUpdate`）（已建置驗證，待實機：硬體掃描、PNG 按鈕移除，「檢查更新」直接開 Releases；peer_update 依使用者 12-29 決定移除，協定的 Update* 訊息保留以相容 0.14，新版收到時忽略，且不再宣告 `update_receiver`）
- [ ] **Phase 1：架構底座與協定解耦**
  - [x] Task 1.1：延伸桌面改為能力協商（移除嚴格版號鎖定）（已建置驗證，待實機）
  - [x] Task 1.2：Mac `AppState` 狀態 Enum 化與子 Store 拆分（已建置驗證，待實機）
  - [x] Task 1.3：`RemoteInputController.swift` 責任拆檔（已建置驗證，待實機）
  - [x] Task 1.4：輸入熱路徑改用定型 C Struct FFI（移除每事件 JSON 編解碼）（已建置驗證，待實機）
  - [x] Task 1.5：重連改採 Happy Eyeballs 平行探測（有線優先搶跑）與對端裝置名稱同步（已建置驗證，待實機）
- [ ] **Phase 2：影像畫質、編碼與低延遲速度升級**
  - [x] Task 2.1：Mac 零拷貝 Annex-B 轉換 + `VTCompressionSession` 參數與長 GOP 優化（已建置驗證，待實機；長 GOP 沿用 1f1dbd3：可要求 IDR 的接收端 20 秒、不能要求的維持 2 秒）
  - [ ] Task 2.2：文字清晰度升級（Full-Range／有線 HEVC 4:4:4、動態比例、HiDPI 與 HEVC flush 優化）（部分完成，已建置驗證，待實機：Full-Range、動態長寬比、HiDPI 選項、flush 縮短；HEVC 4:4:4「文字銳利」已實作：兩端以獨立探測確認硬體支援（M2 Pro 輸出 RExt 4:4:4，Iris Xe 的系統 HEVC MFT 在軟體與 D3D11 模式都輸出 AYUV），協定 `StreamPrepare.chroma`、Windows AYUV 解碼與呈現、Mac BGRA→4:4:4 轉換（1080p 約 1.5 ms）與首幀 `hvcC` 檢查，完整串流待實機。120 fps 與 10-bit 未做：接收端與虛擬顯示器目前只支援 30／60 fps，10-bit 需 P010／Y410 呈現路徑）
  - [x] Task 2.3：Windows 接收端改用 `FLIP_DISCARD` Child HWND + 低延遲呈現（保留 GDI fallback）（已建置驗證，待實機；影像縮放本來就在 VideoProcessorBlt 完成，D2D 只做 1:1 繪製，內插調整只用在游標；GPU 失敗路徑需在 Windows 實機以 SHARESCREEN_SOFTWARE_VIDEO 與裝置移除驗證）
  - [ ] Task 2.4：Windows → Mac 反向分享改為 DXGI Desktop Duplication + GPU NV12 + 硬體 MFT（部分完成，已建置驗證，待實機：DXGI、GPU NV12、硬體 MFT 與低延遲已在 1f1dbd3；本次加上畫面不變不編碼與 High Profile，匯入檢查通過。1080p60 已實作：Mac 檢視端宣告 1080p60 低延遲 H.264（每秒取幀 120 次），Windows 送出端依宣告以 60 fps 編碼、位元率上限 14 Mbps，舊版 Mac 維持 30 fps，待實機。WGC 備援與 IMFDXGIDeviceManager 零拷貝未做）
  - [x] Task 2.5：傳輸層調優（`TCP_NODELAY`／有界緩衝）與高靈敏度 `RateControl`（已建置驗證，待實機；nodelay 與 512 KiB SO_SNDBUF 原本就有；DataRateLimits 隨 adapt 更新已在 Task 2.1）
- [ ] **Phase 3：產品功能與心智模型收斂**
  - [x] Task 3.1：改為「對等待機模式」（移除手動角色切換）與核心流程自動化（一鍵連線並控制、自動停啟切畫質／裝置、自動多介面監聽、單外接螢幕自動預選）——已建置驗證，待實機：對等待機、連入核准、多介面監聽、一鍵連線並控制、新裝置共用修飾鍵、單外接螢幕預選（既有）；使用中改畫質或延伸目標自動停止再重啟、控制中改修飾鍵自動停止控制再開始、連線中切換已配對裝置、對方螢幕 `stable_id` 全部相符時自動套用保存的排列。放開吸附沿用既有的 18 pt 貼齊半徑，未另做強制吸附。SPEC.md 有他人未提交變更，本次未改；Mac↔Mac、Win↔Win 待實機。
  - [x] Task 3.2：剪貼簿圖片自動轉碼（TIFF/DIB → PNG、記住偏好免重開）與串流化多檔傳輸——已建置驗證，待實機。圖片轉碼與跟隨共用剪貼簿開關的圖片同步在 0.14 已存在，本次未改；檔案上限 256 MiB 以 Hello `large-files` 協商。
  - [x] Task 3.3：跨螢幕游標落點漣漪（Cursor Ripple）與輕量狀態 HUD——已建置驗證，待實機：Mac HUD（鎖定游標、安全輸入暫停、延伸桌面開關、緊急停止）、游標返回 Mac 的 280 ms 漣漪、減少動態效果與「狀態提示」開關；Windows HUD（`status_hud.hpp`：WS_EX_NOACTIVATE｜WS_EX_TRANSPARENT 膠囊，延伸桌面開關、Mac 開始／停止控制時顯示 1.5 秒，設定頁開關存於 HKCU\\Software\\ShareScreen\\StatusHud；鎖定游標與安全輸入暫停只發生在 Mac 端，由 Mac HUD 顯示）。
- [ ] **Phase 4：前端設計重構 — 設計系統與 Mac SwiftUI**
  - [x] Task 4.1：升級雙端語意化 Design Token 與 Light／Dark 雙主題——已建置驗證，待實機。偏差：暗色 accent 維持 `0x2F6FE0`（規劃書的 `0x3B82F6` 上白字只有 3.68:1，未達 AA）；側邊欄維持色票底色，未加 `.ultraThinMaterial`。
  - [ ] Task 4.2：側邊欄 5 頁減為 3 頁（首頁／螢幕／設定）、`SessionCard` 瘦身與 `SetupCard` 精靈化——部分完成，已建置驗證，待實機：雙端 3 頁側邊欄（⌘／Ctrl＋1–3；裝置併入首頁、診斷併入設定）、設定精靈收合、首頁 SessionCard 移除速度與說明折疊、檔案傳輸移到首頁、3 個畫質情境、3 段斷線後選單。首頁已配對裝置卡片（Mac 為裝置卡片清單、Windows 改為一列卡片）。未做：選單列傳檔（Task 4.4）、「銳利」只到 1440p。
  - [x] Task 4.3：「螢幕」分頁內嵌互動式 `ArrangeView` 與右側 Inspector——已建置驗證，待實機：排列畫布內嵌「螢幕」頁、移除獨立排列視窗（選單列改切到「螢幕」頁）、右側 Inspector（窄時折到下方：名稱、來源、尺寸、設為延伸目標、畫質）、兩台電腦不同色相與角落系統圖示、延伸中螢幕高亮與畫質標籤、空狀態、縫隙中點浮動「貼齊此邊」（拖曳時隱藏，下方保留說明文字）、控制中以 `TimelineView` 每 0.2 秒更新的游標圓點（讀主執行緒上的 `input.point`，不觸發整頁重繪）。
  - [x] Task 4.4：`ConnectionDiagram` 即時畫質膠囊與 `MenuBarExtra(.window)` Popover 化——已建置驗證，待實機。膠囊以全形逗號分隔（例：有線，2 ms，1080p60 HEVC），不用中間點。
  - [x] 複製貼上傳檔（實作完成，尚未實機驗收；使用者 12-30 選定「攔截 ⌘V 後下載，再送出貼上」）：複製檔案時只宣告檔名與大小（`ClipboardFiles`），貼上時才傳；只在兩端 Hello 都列出 `file-paste` 時使用，舊版維持原傳檔。
    - 第一版只涵蓋 Mac 主控期間：游標在 Mac 時攔截 ⌘V，向 Windows 要檔（`FilePasteRequest`），收進暫存資料夾後放上 Mac 剪貼簿並重送 ⌘V；游標在 Windows 時攔截送往 Windows 的 V，先推檔，Windows 放上 `CF_HDROP` 並回 `FilePasteReady` 後才送出按鍵。
    - 輸入安全：只吞 V，不攔修飾鍵；取消、停止控制、斷線或游標已換到另一台時不貼上；補送的修飾鍵一律成對放開。未做逾時，大檔案靠進度視窗的「取消」。
    - 只傳一般檔案（不含資料夾），一次最多 32 個，單檔上限 256 MiB；Mac 與 Windows 都顯示不搶焦點的進度視窗並可取消（Windows 為 `paste_panel.hpp`，右下角）；選單或右鍵貼上先不做（需先把檔案放上剪貼簿，與「貼上時才傳送」衝突）。
    - 階段：(1) 協定與 session 核心 (2) Mac 攔截與進度 (3) Windows 剪貼簿 (4) 移除「傳送檔案／另存檔案」、實機驗收。Windows 本機鍵盤貼上留待下一版。
  - [x] Task 4.5：細節打磨（檔案另存保留安全原檔名與拖放高亮、配對碼分組倒數、診斷收進設定頁、極簡文案瘦身）——已建置驗證，待實機：另存預設檔名與大小格式、拖放高亮、行內傳送確認（取代 NSAlert，傳送在右）、接收卡片顯示裝置名稱並移出撤銷配對、確認對話框補取消、配對碼 XXX XXX 分組／複製／120 秒倒數、頂部狀態點擊改捲到設定的診斷區、Mac 13 段常駐長說明改短句加滑鼠提示、alert 移到主視窗（排列視窗已移除）；設定頁診斷卡加入 4 項即時 KPI（往返延遲、影像速率、Windows 顯示 fps、Mac 編碼），逐項技術細節仍留在「連線詳情」視窗供除錯；Windows 文案瘦身（5 句縮短、設定卡說明不再指向已移除的「裝置」頁、通知區「離開」統一為「結束 ShareScreen」）。
- [ ] **Phase 5：Windows 管理視窗重構與雙端對齊**
  - [ ] Task 5.1：拆分 `manager.cpp` 並導入 Stack/Flex Layout Helper（消除硬編碼座標）——部分完成，已建置驗證，待實機：新增 `manager_layout.hpp`（`vstack`／`hstack`／`scale`）、`manager_rpc.hpp`（JSON 呼叫、跳脫與解析快取）、`manager_theme.hpp`（主題選擇與色值轉換）；設定頁四張卡片的起點與等分列（側欄分頁、裝置分頁）改由流式排版計算，主機測試確認與舊座標逐點相同，並涵蓋 100%／125%／150% DPI；首頁「控制其他電腦」已配對時的 4 列（裝置卡片、位址切換、手動位址、狀態行）與配對表單展開後的兩個位置改由 `homeColumn()` 計算，主機測試確認與舊座標相同、列不重疊，Windows UI 夾具輸出不變。未做：配對表單本身與裝置頁（page 2）的條件座標仍是手寫數字；DWM 與 owner-draw 繪製仍在 manager.cpp。
  - [x] Task 5.2：狀態更新改由 Rust 事件推送（取代 1 秒輪詢）——已建置驗證，待實機：共享程序回報內容改變、程序結束與自動重啟時，Rust 呼叫 `ss_manager_notify()`，以 `PostMessageW(WM_APP+3)` 通知視窗；多執行緒同時通知會合併成一則訊息（主機測試 8 執行緒×1000 次只送出 1 則）。保底計時器平時 5 秒，只有配對碼顯示中、主控連線、切換角色或背景作業時維持 1 秒。Rust 端不直接操作 HWND。
  - [x] Task 5.3：對齊新版雙主題色票、頂部緊急停止列、首頁瘦身與 `controller.cpp` 體驗統一——已建置驗證，待實機：管理視窗跟隨 `AppsUseLightTheme` 並在 `WM_SETTINGCHANGE` 切換（4.1 已做，主題讀取移到 `manager_theme.hpp` 共用）（2026-12-31 已撤回：兩端改用單一深色柔霧青色票，不再跟隨系統深淺色，見 `docs/UI_GUIDELINES.md` 第 4 節。）；頂部「停止」按鈕在每頁都是紅色；側欄 3 頁（4.2）；分享確認的 `\\n` 誤寫已修正；傳送檔案改為先選檔，再以實際檔名與大小確認（拖放同樣）；控制視窗套用雙主題色票與深色標題列，右上新增「收合為右側邊緣（F8）」，Windows 拒絕前景切換時藍邊展開 2 秒顯示「點一下開始控制」。首頁已配對裝置改為一列 owner-draw 卡片（取代下拉選單，Windows UI 夾具測試與截圖確認）。`check_distribution.py` 因 `dist/` 為舊封裝而失敗，於 6.3 重新封裝後驗證。
- [ ] **Phase 6：SSDLC 安全測試、實機驗收清單重整與全量驗證**
  - [x] Task 6.1：補齊協定與影像封包 Fuzzing / 屬性測試，以及 C++ 原生測試編譯靜態檢查——已完成：`sharescreen-protocol/tests/malformed.rs`（5 項）與 `video.rs` `malformed_tests`（3 項）以固定種子產生超長長度、截斷 NALU、非法 UTF-8、深層巢狀、極端解析度、亂序與溢位序號、SSVIDEO1 標頭等輸入，全數回傳錯誤且無 panic；`scripts/check_receiver_geometry.sh` 以 ASan＋UBSan 執行 7 個 C++ 主機測試。0.15 未新增相依套件，`deny.toml` 不需變更；本機未安裝 cargo-deny，由 CI 執行。`docs/THREAT_MODEL.md` 已同步 0.15 實作（該檔為未追蹤檔案，未納入提交）。
  - [x] Task 6.2：精簡 `HARDWARE_ACCEPTANCE.md` 為常駐回歸矩陣並加入 0.15 畫質／延遲驗收項——已完成：0.6.6 至 0.14.2 的版本專屬清單併入版本無關的第 10–13 節（游標軌跡與方向鍵、效能量測方法、剪貼簿與檔案、共用游標與 Windows 主控），移除已刪除的「僅剪貼簿」與手動角色流程；新增第 14 節「0.15 新增驗收項」（P0 安全、影像與編碼基準、連線與待機、前端與日常體驗）。第 1 節矩陣有他人未提交的修改，本次未動。
  - [x] Task 6.3：執行 `scripts/verify.sh` 與 `scripts/build_all.sh` 並更新文件——已完成（2026-12-29）：`verify.sh` 全部 PASS（Swift 357 項、Rust、C++ ASan＋UBSan、Windows UI 測試編譯、sim demo）；因上一版使用本機自簽身分，以 `scripts/build_update.sh`（沿用「ShareScreen Local Development」）完成 Windows 安裝包、Mac App、DMG 與 `check_distribution.py`，雜湊見 `dist/SHA256SUMS`。過程中修正 `tests/workspace.cpp` 跟上 4.1 色票與 5.1 RPC 變更。CHANGELOG 未實機項目均標「尚未實機驗收」。

---

## 1.5 Phase 0：減法清理（先瘦身再重構）

> 產品核心定位收斂為：**跨平台無縫共用鍵鼠（完整支援 Mac↔Win、Mac↔Mac、Win↔Win 與共用游標）＋ 低延遲獨立延伸桌面 ＋ 剪貼簿與拖曳傳檔**。以下 3 個 Task 優先移除重疊與低價值過渡功能，大幅降低後續重構複雜度（協定層對舊版對端仍維持安全拒絕或相容）。

### Task 0.1：移除舊版 0.11.0 斷線反向鍵鼠與「僅剪貼簿模式」
- **涉及檔案**：
  - `apps/macos/Sources/ShareScreenApp/WorkspaceView.swift`、`WorkspaceSessionCard.swift`、`WorkspaceSettingsTab.swift`、`AppState+Connection.swift`
  - `crates/sharescreen-windows/native/manager.cpp`、`crates/sharescreen-windows/src/manager.rs`
- **實作細節**：
  1. 移除 0.11.0 需斷線交換方向的「讓對方控制本機（`reverseRequested`）」UI 入口與專屬狀態分支（保留正常的「控制其他電腦 / 接受控制」角色切換，完整支援 Mac↔Win、Mac↔Mac、Win↔Win）。
  2. 移除 `clipboardOnly`／`textSession` 模式與 Windows 首頁「僅剪貼簿」按鈕；一般連線在未啟動鍵鼠控制時本來即只同步剪貼簿。
- **驗收條件**：`cargo test` 與 `swift test` 更新並通過，無殘留無效按鈕或死分支。

### Task 0.2：收斂雙向鍵鼠為單一「共用游標」方案
- **涉及檔案**：
  - `apps/macos/Sources/ShareScreenApp/WorkspaceSessionCard.swift`、`RemoteInputController.swift`
  - `crates/sharescreen-windows/native/controller.cpp`、`crates/sharescreen-windows/native/manager.cpp`
- **實作細節**：
  1. 以「共用游標（`sharedPeerInput`）」作為連線期間不斷線雙向鍵鼠的唯一機制；移除重疊的 `DeskGrant` 邀請確認流程、`ss_desk_pad` 雙向邀請白底彈窗與 `SessionCard` 雙向邀請條。
  2. 保留正常角色切換（Mac↔Mac、Win↔Win、Win 主控 Mac 的標準控制與 F8 邊緣跨屏）。
- **驗收條件**：Mac↔Win 與同平台角色切換、共用游標測試皆通過。

### Task 0.3：移除 `layout_editor.hpp`、手動 `.pem` UI 與前台「獨立幀」開關
- **涉及檔案**：
  - `crates/sharescreen-windows/native/layout_editor.hpp`、`manager.cpp`
  - `apps/macos/Sources/ShareScreenApp/WorkspaceSettingsTab.swift`、`WorkspaceSessionCard.swift`、`Quality.swift`
- **實作細節**：
  1. 螢幕排列統一由主控端編輯；刪除 Windows 端 `layout_editor.hpp` 提議視窗與 Mac 端 `layoutProposal` 審核條（Windows「螢幕」頁改為唯讀排列預覽）。
  2. 從 Mac 診斷頁與 Windows 裝置頁移除手動 `.pem` 匯出／匯入與 64 字元 SHA-256 輸入表單（全面使用 SPAKE2 六位配對碼）。
  3. 從前台畫質設定移除「H.264 獨立幀」手動選項，僅保留為背景自動相容備援。
- **驗收條件**：`scripts/verify.sh` 全部通過。

### Task 0.4：移除硬體埠掃描、手動 PNG 按鈕與遠端推送更新
- **涉及檔案**：
  - `apps/macos/Sources/ShareScreenApp/HardwareConnections.swift`、`WorkspacePanels.swift`、`FileTransfer.swift`、`WorkspaceView.swift`
  - `crates/sharescreen-session/src/peer_update.rs`、`crates/sharescreen-windows/native/manager.cpp`
- **實作細節**：
  1. 移除背景 USB/Thunderbolt 硬體連接埠掃描模組（`HardwareConnections.swift` 與 `HardwarePanel`）；改以既有網路介面類型（有線直連 vs Wi-Fi）＋ RTT 呈現連線品質，僅在目前走 Wi-Fi 時於連線狀態／診斷處顯示一句簡短提示（如「目前為 Wi-Fi，改接支援網路的 USB4／Thunderbolt 或乙太網路線可降延遲」）。
  2. 移除 `FileTransfer.swift` 中多餘的「傳送剪貼簿 PNG」手動按鈕（改由 Task 3.2 剪貼簿自動圖片同步取代）。
  3. 移除 Mac 遠端推送 Windows 安裝檔更新（`peer_update.rs`、Mac 更新進度卡、Windows `auto_update` 選項）與多餘的背景更新查詢彈窗；雙端「檢查更新」統一直接開啟 `https://github.com/guan4tou2/ShareScreen/releases`。
- **驗收條件**：`scripts/verify.sh` 全部通過，相關過時測試一併清理。

---

## 2. Phase 1：架構底座與協定解耦

### Task 1.1：延伸桌面改為能力協商（移除嚴格版號鎖定）
- **背景問題**：`apps/macos/Sources/ShareScreenApp/Quality.swift` 的 `StreamProfile.compatible(_:)` 與 `docs/SPEC.md` 目前要求兩端版本完全相等才允許啟動 Mac 延伸桌面，造成雙機更新摩擦。
- **涉及檔案**：
  - `crates/sharescreen-protocol/src/frames.rs`、`crates/sharescreen-protocol/src/roles.rs`
  - `crates/sharescreen-session/src/video.rs`、`crates/sharescreen-session/src/session.rs`
  - `apps/macos/Sources/ShareScreenApp/Quality.swift`、`apps/macos/Sources/ShareScreenApp/AppState+Stream.swift`
  - `crates/sharescreen-windows/src/receiver.rs`
- **實作細節**：
  1. 在 `Hello` / 能力宣告中新增結構化影像能力欄位（例如 `video_codecs: ["h264_intra", "h264_inter", "hevc_inter", "hevc_444"]`、`max_width`、`max_height`、`max_fps`、`color_ranges: ["studio", "full"]`），使用 `#[serde(default)]` 維持對舊版的向後相容。
  2. 當舊版對端未帶新欄位時，依既有 `video_inter` / 版本規則推導預設能力，不中斷連線。
  3. 修改 `StreamProfile.candidates(peer:platform:)` 改為根據協商出的 `PeerVideoCapabilities` 過濾候選格式，不再用 `version == local` 一刀切拒絕。
- **驗收條件**：
  - Rust protocol／session 單元測試覆蓋：新舊版互通、不支援 HEVC 時自動降級 H.264、兩端皆支援時正確選到最高共同能力。
  - Swift `QualityTests` 通過並新增能力交集測試。

### Task 1.2：Mac `AppState` 狀態 Enum 化與子 Store 拆分
- **背景問題**：`AppState.swift` 含 40+ `@Published` 屬性與大量魔法字串（`"idle"`, `"connected"`, `"off"`, `"error"`, `"waiting_approval"`），容易產生非法狀態組合與過度重繪。
- **涉及檔案**：
  - `apps/macos/Sources/ShareScreenApp/AppState.swift` 及所有 `AppState+*.swift`
  - 所有觀察 `AppState` 的 SwiftUI View
- **實作細節**：
  1. 定義型別安全狀態列舉：
     - `ConnectionPhase`: `.disconnected`, `.connecting`, `.connected`, `.updating`, `.error(String)`
     - `PairingPhase`: `.idle`, `.connecting`, `.waitingApproval`, `.complete`, `.failed(String)`
     - `VideoPhase`: `.off`, `.preparing`, `.active`, `.stopping`, `.error(String)`
  2. 將 `AppState` 拆為協調層（Coordinator）＋ 4 個獨立 `ObservableObject` 子 Store：
     - `ConnectionStore`（連線狀態、角色、網路快照、路徑復原、對端版本）
     - `ArrangementStore`（`blocks`、`displayNames`、`nearGaps`、草稿與套用狀態）
     - `StreamStore`（`videoPhase`、`streamProfile`、`receiverMonitor`、編碼與畫質效能）
     - `PairingStore`（探索清單、配對碼、配對階段、已配對裝置清單）
  3. 各 View 只以 `@ObservedObject` 觀察自己需要的子 Store，減少無關重繪。
- **驗收條件**：
  - 全專案移除對 `connectionState == "connected"`、`videoPhase == "active"`、`pairingPhase == "idle"` 等字串比對。
  - `swift test` 全部通過。

### Task 1.3：`RemoteInputController.swift` 責任拆檔
- **背景問題**：`RemoteInputController.swift` 達 1,200 行，單檔過長不易閱讀與除錯。
- **涉及檔案**：
  - `apps/macos/Sources/ShareScreenApp/RemoteInputController.swift`
  - 新增 `EventTapLifecycle.swift`、`RemoteInputDispatcher.swift`、`DeskInputConsumer.swift`
- **實作細節**：
  - 依責任拆分為：CGEventTap 建立／重啟／安全輸入與前景租約管理、本機→遠端指標與鍵盤／捲動分派、雙向 DeskEvent 與反向事件消費。保持行為與現有測試完全一致。
- **驗收條件**：
  - 單檔不超過 400 行，`swift test` 與 `swift-format` lint 全部通過。

### Task 1.4：輸入熱路徑改用定型 C Struct FFI（移除每事件 JSON 編解碼）
- **背景問題**：`SessionBridge.swift` 目前在 Event Tap 回呼內將每筆移動／捲動／按鍵事件轉成 `[String: Any]` 再序列化為 JSON 字串過 C ABI 給 Rust 反序列化，在高回報率滑鼠或持續觸控板操作時會增加事件等待抖動與記憶體分配。
- **涉及檔案**：
  - `crates/sharescreen-session/src/ffi.rs`、`crates/sharescreen-session/include/sharescreen_session.h`
  - `apps/macos/Sources/ShareScreenApp/SessionBridge.swift`
- **實作細節**：
  - 新增定型 C ABI 函式（如 `ss_session_send_move`、`ss_session_send_scroll`、`ss_session_send_button`、`ss_session_send_key`），內部攔截 panic 並直接建構內部事件送入既有有界通道。
  - 保留舊 JSON 入口供低頻控制訊息與既有測試相容。
- **驗收條件**：
  - `crates/sharescreen-session/tests/ffi_header.rs` 與 `abi_check.c` 通過，`swift test` 全部通過。

### Task 1.5：重連改採平行探測（Happy Eyeballs）與裝置名稱同步
- **背景問題**：斷線重連目前依序嘗試候選位址，若首選失效會卡在逾時數秒；此外 Windows 端「裝置」清單目前只顯示 `裝置 a1b2c3d4`，缺乏可讀的對方裝置名稱。
- **涉及檔案**：
  - `apps/macos/Sources/ShareScreenApp/AppState+Connection.swift`、`Devices.swift`
  - `crates/sharescreen-protocol/src/frames.rs`、`crates/sharescreen-windows/src/manager.rs`
- **實作細節**：
  - 多候選重連改為有線位址領先 100 ms、其餘已配對候選並行探測（仍嚴格驗證相同葉憑證指紋），最快成功者勝出並取消其餘探測。
  - 在已認證的 Hello 中交換可選 `display_name` 並持久化至雙端裝置清冊，讓 Windows 端也能顯示如 `MacBook Pro` 等可讀名稱。
- **驗收條件**：
  - 連線復原測試驗證並行探測與失敗取消；裝置名稱測試驗證新舊版互通與安全字元過濾。

---

## 3. Phase 2：影像畫質、編碼與低延遲速度升級

> 本階段針對實碼盤點出的 5 個核心瓶頸逐一優化，涵蓋 Mac 擷取編碼、文字清晰度、Windows GPU 呈現、Windows→Mac 反向擷取、以及傳輸與碼率控制。

### Task 2.1：Mac 零拷貝 Annex-B 轉換 + `VTCompressionSession` 參數與長 GOP 優化
- **現況瓶頸**（見 `apps/macos/Sources/ShareScreenApp/DisplayStreamEngine.swift`）：
  1. `encoded(_:generation:ageMS:)` + `annexB(_:)` 每幀執行 4 次記憶體拷貝（`CMBlockBufferCopyDataBytes` → `[UInt8](avcc)` → `result.append` → `annex.append`），高解析度 60fps 下造成顯著 CPU 開銷與延遲抖動。
  2. `keyFrameInterval = fps * 2` 每 2 秒強制一次大 IDR；在 TCP 可靠傳輸下會製造週期性碼率尖峰與排隊抖動。
  3. `kVTVideoEncoderSpecification_EnableLowLatencyRateControl` 在 HEVC 下直接設為 `false`，且未設定 `kVTCompressionPropertyKey_DataRateLimits`（峰值碼率上限）。
- **實作細節**：
  1. **單次掃描寫入 Annex-B**：
     - 改用 `CMBlockBufferGetDataPointer`（若非連續才回退單次 `CMBlockBufferCopyDataBytes`），預先估算總長度並 `annex.reserveCapacity(headerBytes + length + 64)`，直接在 `UnsafeBufferPointer<UInt8>` 上解析 4-byte length prefix 並寫入 `[0,0,0,1]` + NALU payload，將 4 次拷貝降為 1 次。
  2. **長 GOP + 按需 IDR**：
     - 有序串流（`profile.inter == true`）將 `MaxKeyFrameInterval` 拉長至 `fps * 15`（15 秒，或由設定決定），並持續依賴既有的 `refreshRequested?()`（接收端解碼器重置／掉鏈時透過 `VideoBackend::take_refresh()` 立即要求 IDR）。
  3. **編碼器低延遲與碼率封頂**：
     - 對 HEVC 優先嘗試啟用 `kVTVideoEncoderSpecification_EnableLowLatencyRateControl: true`；若 `VTCompressionSessionCreate` 失敗再自動回退 `false`。
     - 設定 `kVTCompressionPropertyKey_DataRateLimits`（例如峰值為 `targetRate * 1.5 / 8` bytes/sec，每 1 秒窗口），防止捲動瞬間爆流量塞爆 TCP send buffer。
     - 確認設定 `kVTCompressionPropertyKey_MaxFrameDelayCount = 1`（或 `0`，視低延遲模式支援），避免編碼器內部緩衝超過 1 幀。
- **驗收條件**：
  - 新增 `DisplayStreamEngineTests` 驗證零拷貝 `annexB` 輸出與原實作逐位元一致，並測多 NALU、非法長度、超界邊界條件。
  - `swift test` 通過。

### Task 2.2：文字清晰度升級（Full-Range／有線 HEVC 4:4:4、動態比例、HiDPI 與 HEVC flush 優化）
- **現況瓶頸**：
  1. 目前固定使用 4:2:0 限幅（`420v`, 16–235），紅底白字與 IDE 小字色度減半模糊且有灰階量化損耗。
  2. `StreamProfile.width = height * 16 / 9` 寫死 16:9，非 16:9 接收螢幕會有黑邊並浪費有效像素。
  3. `flushOnIdle` 固定延遲 `65 ms` 補送最後一幀來避開 Intel HEVC MFT hold-1-frame 問題，造成每次操作結尾固定多 65 ms 延遲。
- **實作細節**：
  1. **Full-Range（0–255）優先**：
     - 當雙端能力協商支援 `color_range: "full"` 時，Mac 端 `SCStreamConfiguration.pixelFormat` 改用 `kCVPixelFormatType_420YpCbCr8BiPlanarFullRange`，VideoToolbox 標記 full range；Windows `GpuPresenter` 對應設 `D3D11_VIDEO_PROCESSOR_NOMINAL_RANGE_0_255`，消除 16–235 壓縮與色偏。
  2. **有線 HEVC 4:4:4 文字銳利模式與高刷／10-bit（選配／能力協商）**：
     - 在設定新增「文字銳利模式（4:4:4，有線建議）」，當雙端皆宣告支援 `hevc_444` 且為有線直連時，Mac 端擷取 `kCVPixelFormatType_32BGRA` / `444` 並以 `kVTProfileLevel_HEVC_Main444_AutoLevel` 編碼，Windows 端探測硬體解碼支援後啟用（不支援則無縫回退 4:2:0 Full-Range）。
     - 若雙端能力協商支援 `max_fps >= 120` 且為有線直連（USB4／高速乙太網路），在畫質設定開放 **120 fps** 檔位（虛擬螢幕與 `SCStreamConfiguration` 同步設為 120 Hz），並可選協商 10-bit（`HEVC Main10`）改善深色介面漸層與小字抗鋸齒。
  3. **動態長寬比與 HiDPI**：
     - 根據選定 Windows 目標螢幕的實際長寬比計算虛擬螢幕尺寸（寬高對齊 16 像素，上限依所選畫質檔位 1080p / 1440p / 4K 決定），讓 16:10、超寬與直立螢幕都能滿版無黑邊。
     - `VirtualDisplayBridge` 在 1440p／4K 檔位提供 HiDPI 模式（例如 2x 邏輯解析度），使 Mac 視窗字體清晰且尺寸自然。
  4. **縮短 HEVC Idle Flush 延遲**：
     - 將 `DisplayStreamEngine.flushOnIdle` 首次延遲從 `65 ms` 降為 `max(16, 1000 / profile.fps)` ms（約 1 個 frame interval），且僅在接收端回報需要 flush 的解碼器上啟用。
- **驗收條件**：
  - 單元測試驗證 16:9、16:10、21:9、直立（9:16）尺寸對齊與邊界值。
  - 雙端能力協商測試確認不支援 4:4:4 或 Full-Range 時安全回退。

### Task 2.3：Windows 接收端改用 `FLIP_DISCARD` Child HWND + 低延遲呈現
- **現況瓶頸**（見 `crates/sharescreen-windows/native/gpu_presenter.hpp`）：
  1. 為保留 GDI fallback，目前在主視窗 HWND 上使用 `BufferCount = 1` + `DXGI_SWAP_EFFECT_DISCARD`，每次 `Present` 必須經過 DWM BitBlt 額外拷貝，增加 16–33 ms 呈現延遲。
  2. `DrawBitmap` 使用 `D2D1_INTERPOLATION_MODE_NEAREST_NEIGHBOR`，非 1:1 縮放時文字與線條會鋸齒化。
- **實作細節**：
  1. **Child HWND 隔離呈現模型**：
     - 在接收視窗下建立一個滿版無邊框子視窗（`WS_CHILD | WS_VISIBLE`，滑鼠事件透傳 `HTTRANSPARENT`）專供 `IDXGISwapChain1` 使用。
     - SwapChain 升級為 `BufferCount = 2`、`DXGI_SWAP_EFFECT_FLIP_DISCARD`；偵測 `DXGI_FEATURE_PRESENT_ALLOW_TEARING` 支援時加上 `DXGI_SWAP_CHAIN_FLAG_ALLOW_TEARING` 並以 `Present(0, DXGI_PRESENT_ALLOW_TEARING)` 呈現，顯著縮短顯示管線延遲。
     - 若 D3D11/DXGI 任一步發生錯誤或裝置遺失（`DXGI_ERROR_DEVICE_REMOVED`），直接 `DestroyWindow(child)` 即可無縫退回父視窗既有 GDI 繪製路徑，完全保留安全網。
  2. **改善縮放與游標疊加**：
     - 當來源與目標為 1:1 像素時用 `NEAREST_NEIGHBOR` 保持像素銳利；非 1:1 縮放時改用 `D2D1_INTERPOLATION_MODE_HIGH_QUALITY_CUBIC`（或 `LINEAR`）。
     - 游標圖層維持獨立重繪，不重跑 `VideoProcessorBlt`。
- **驗收條件**：
  - Windows 原生測試／交叉編譯通過，既有 `receiver_policy` / `cursor_overlay` / `aspect_fit` 測試通過。
  - 模擬 GPU 失敗路徑確認 child HWND 銷毀後 GDI fallback 正常繪製。

### Task 2.4：Windows → Mac 反向分享改為 DXGI Desktop Duplication + GPU NV12 + 硬體 MFT
- **現況瓶頸**（見 `crates/sharescreen-windows/native/capture.cpp` 與 `avc_encoder.hpp`）：
  - 目前每幀重建 `CreateDCW` + `CreateDIBSection` + GDI `StretchBlt(HALFTONE)`，再在 CPU 用雙重 `for` 迴圈把 BGR24 逐像素轉成 NV12，最後餵給預設 `CLSID_CMSH264EncoderMFT`（Baseline Profile, 固定 9 Mbps）。CPU 佔用極高、延遲大且上限卡在 30 fps。
- **實作細節**：
  1. **DXGI Desktop Duplication 擷取（含 WGC 現代備援）**：
     - 實作 `DxgiCapturer`（`IDXGIOutput1::DuplicateOutput`），綁定目標螢幕。畫面無變化時直接跳過編碼（節省頻寬與 CPU）；若遇到 `DXGI_ERROR_ACCESS_LOST`（解析度變化／桌面切換）自動重建或安全回報不可用。
     - 若 Desktop Duplication 不可用（例如部分混合 GPU 筆電情境），優先退回 **Windows Graphics Capture（WGC）** 維持 GPU 零拷貝，最後才保留既有 GDI 路徑作為相容性 fallback。
  2. **GPU 色彩轉換與硬體編碼**：
     - 使用 `ID3D11VideoProcessor` 在 GPU 內將擷取到的 BGRA 紋理直接縮放並轉成 NV12（BT.709），零 CPU 像素迴圈。
     - 透過 `MFTEnumEx` 優先列舉 `MFT_ENUM_FLAG_HARDWARE` 的 H.264（與可選 HEVC）編碼器並綁定 `IMFDXGIDeviceManager`，啟用 `CODECAPI_AVLowLatencyMode`、High Profile 與依設定調整位元率／幀率（支援 1080p60）。
- **驗收條件**：
  - Windows 交叉編譯與單元測試通過；`check_windows_imports.py` 核對新增 DLL 匯入皆為 Windows 11 內建系統庫。

### Task 2.5：傳輸層調優與高靈敏度 `RateControl`
- **現況瓶頸**（見 `crates/sharescreen-session/src/video.rs` 與 `apps/macos/Sources/ShareScreenApp/Quality.swift`）：
  - `RateControl` 每秒取樣一次，需連續 3 秒惡化才降 25%，對 Wi-Fi 瞬時波動反應太慢；且未同步更新 `DataRateLimits`。
- **實作細節**：
  1. **Socket 調優**：確認影像 TCP 連線明確設定 `set_nodelay(true)`，並為傳送端設定合理的 `SO_SNDBUF` 上限（例如 256 KiB–512 KiB，避免作業系統自動擴張到數 MB 產生 bufferbloat）。
  2. **趨勢估測與平滑發送（Trendline BWE + Pacing）**：
     - `RateControl` 取樣週期縮短為 500 ms；除了既有丟幀／寫入耗時閾值外，追蹤單向排隊延遲的滑動趨勢（斜率持續上升即提前 15%–25% 降速，避免等到緩衝爆滿才反應）；恢復時維持穩定探測（每次 +10%）。
     - 在 `crates/sharescreen-session/src/video.rs` 寫入大型影格（特別是 IDR）時，加入輕量 Token-Bucket 節流平滑寫出（依目前目標碼率分塊寫入），避免單幀尖峰塞爆 Wi-Fi 或網卡緩衝；實作須完全從頭撰寫，不複製任何外部 AGPL 程式碼。
     - `DisplayStreamEngine.adapt(...)` 調整 `AverageBitRate` 時同步更新 `DataRateLimits`。
- **驗收條件**：
  - `QualityTests` 擴充模擬 Wi-Fi 突發擁塞與恢復情境，驗證 1 秒內降速、恢復平滑無震盪。

---

## 4. Phase 3：產品功能與心智模型收斂

### Task 3.1：對等待機模式與核心流程自動化（支援 Mac↔Win、Mac↔Mac、Win↔Win）
- **背景問題**：每台電腦都要手動切換「控制其他電腦 / 接受控制」兩套互斥介面；「連線」與「開始控制」需分兩次點擊；改畫質／換裝置／改修飾鍵前被鎖死須手動先停；單外接螢幕仍需手動選目標。
- **實作細節**：
  1. **對等待機模式（取代手動角色切換）**：
     - 移除頂部「控制其他電腦 / 接受控制」兩套互斥介面切換。
     - App 啟動後即在背景自動監聽所有合規明示介面（最多 8 個，拒絕 wildcard），準備接受已配對裝置連入（可在設定選擇「已配對自動允許」或「每次連入跳通知確認」，未配對裝置一律拒絕）。
     - 使用者在首頁點選任意已配對電腦（Mac 或 Windows）即可主動發起連線與控制；建立連線後自然確定主從方向，斷線後自動回到對等待機。
  2. **一鍵連線並控制**：已配對且權限與排列就緒時，首頁主按鈕直接為「連線並開始控制」（「僅連線」收進次要選單；仍嚴格維持睡眠喚醒／斷線重連不自動搶鍵鼠紅線）。
  3. **自動安全停啟**：允許在使用中直接變更畫質、修飾鍵或切換已配對裝置，變更時自動安全釋放輸入／停止串流 → 套用新設定 → 重新啟動。
  4. **自動化預設最佳化**：
     - 對方僅有 1 台外接螢幕時自動預選為延伸目標（內建面板仍維持須明確選擇）。
     - 已配對裝置預設開啟自動探索與有線優先；若目前在線螢幕 `stable_id` 完全符合已保存且合法連通的排列，自動套用免手動重按「套用」；拖曳放開時由排列引擎強制無縫吸附，減少「貼齊此邊」額外步驟。
     - Mac 偵測對端為 Windows 時，預設修飾鍵採直覺共用模式（`⌘C/V` 與 `Ctrl+C/V` 皆可複製貼上）。
  5. 同步更新 `docs/SPEC.md` 與 `docs/QUICK_START.md`。
- **驗收條件**：
  - Swift `WorkspacePresentationTests` / `SessionRolesTests` 更新並通過；Mac↔Win、Mac↔Mac、Win↔Win 皆可正常發起或接受連線。

### Task 3.2：剪貼簿圖片自動轉碼與串流化多檔傳輸
- **背景問題**：非 PNG 圖片（macOS 截圖 TIFF、Windows DIB）無法同步；檔案傳輸上限 16 MiB、全放記憶體、接收端只保留最新一份且入口藏在設定頁。
- **實作細節**：
  1. **圖片轉碼與偏好持久化**：
     - 將「允許同步剪貼簿圖片（PNG）」改為各裝置記住的永久偏好開關（兩端皆開啟即自動生效，免每次連線重開），並維持嚴格排除密碼管理器機密剪貼簿項目。
     - Mac 端 `ClipboardSync.swift` 讀取剪貼簿時，若無原生 PNG 但有 TIFF／圖片資料，透過 `NSBitmapImageRep` 轉為 PNG（檢查轉碼後 ≤ 4 MiB、單邊 ≤ 8192 px）再送出。
     - Windows 端 `clipboard.rs` 若無原生 PNG 但有 `CF_DIB` / `CF_DIBV5`，經 WIC 轉為 PNG（同樣受大小與尺寸保護）後送出。
  2. **檔案傳輸升級**：
     - `crates/sharescreen-session` 檔案接收端改為寫入受限權限（`0600`）的暫存檔而非全留記憶體，將單檔上限放寬至 256 MiB（可設定），支援串流進度回報與多檔待收佇列（每筆顯示檔名、大小、另存／略過按鈕），關閉連線或 App 時自動清理未另存暫存檔。
- **驗收條件**：
  - Rust `clipboard_sync` 與檔案傳輸整合測試覆蓋：大於 16 MiB 檔案、連續傳送多檔、中斷取消清理暫存檔、超限拒絕。

### Task 3.3：跨螢幕游標落點漣漪（Cursor Ripple）與輕量狀態 HUD
- **實作細節**：
  1. **狀態 HUD（Mac & Windows）**：
     - 實作非搶焦點、滑鼠穿透（`ignoresMouseEvents = true` / `WS_EX_TRANSPARENT | WS_EX_NOACTIVATE`）的浮動膠囊 HUD，於以下事件在主螢幕上方置中顯示 1.5 秒：
       - `Ctrl+Option+L` 鎖定／解鎖游標所在電腦
       - 安全輸入自動暫停控制
       - 延伸桌面開啟／關閉
       - 緊急停止已釋放輸入
     - 遵守系統「減少動態效果（Reduce Motion）」設定，並提供設定開關可關閉。
  2. **游標落點漣漪（Mac 端先實作，Windows 端可選）**：
     - 當游標剛從遠端返回 Mac 螢幕時，在落點播放 280 ms 的柔和擴散圓環，幫助多螢幕環境快速定位游標。
- **驗收條件**：
  - 確認 HUD 與漣漪視窗永不搶前景焦點、不干擾 `ForegroundLease` 與 `EventTap`。

---

## 5. Phase 4：前端設計重構 — 設計系統與 Mac SwiftUI

### Task 4.1：升級雙端語意化 Design Token 與 Light／Dark 雙主題
- **現況問題**：`scripts/workspace_ui.py` 目前只輸出單一偏平的深灰色票（`0x323236` / `0x3A3A3F` / `0x56565E`），明度差小且不跟隨系統亮暗模式。
- **涉及檔案**：
  - `scripts/workspace_ui.py`
  - 自動生成的 `apps/macos/Sources/ShareScreenApp/WorkspaceUI.swift` 與 `crates/sharescreen-windows/native/workspace_ui.hpp`
  - `apps/macos/Sources/ShareScreenApp/WorkspaceChrome.swift`
- **實作細節**：
  1. 在 `scripts/workspace_ui.py` 定義兩套語意 Token（`dark` 與 `light`）：
     - **Dark**：`canvas: 0x1C1D21`、`sidebar: 0x22242A`、`card: 0x262830`、`hero: 0x22252E`、`well: 0x2F323C`、`line: 0x3A3D48`（或低透明邊框）、`ink: 0xF5F6F8`、`muted: 0x9CA0AE`、`accent: 0x3B82F6`。
     - **Light**：`canvas: 0xF4F5F7`、`sidebar: 0xECEEF2`、`card: 0xFFFFFF`、`hero: 0xF8F9FB`、`well: 0xE6E9EF`、`line: 0xD8DCE4`、`ink: 0x181A20`、`muted: 0x5E6472`、`accent: 0x2563EB`。
  2. Mac 端 `WorkspacePalette` 改用動態 `NSColor(name:dynamicProvider:)` 自動跟隨系統外觀，側邊欄背景搭配輕量 `.ultraThinMaterial`。（2026-12-31 已撤回：兩端改用單一深色柔霧青色票，不再跟隨系統深淺色，見 `docs/UI_GUIDELINES.md` 第 4 節。）
  3. 維持高對比度無障礙（WCAG AA 以上）與系統 High Contrast 覆寫邏輯。
- **驗收條件**：
  - 執行 `python3 scripts/workspace_ui.py` 重新生成雙端標頭並通過現有 `WorkspacePresentationTests` 與 `workspace_ui` 測試。

### Task 4.2：側邊欄 5 頁減為 3 頁、`SessionCard` 瘦身與 `SetupCard` 精靈化
- **現況問題**：5 個側邊欄分頁（首頁／螢幕／裝置／設定／診斷）切得太碎；`SessionCard` 塞入過多元素；首頁與「螢幕」重複渲染完整卡片；`SetupCard` 將 4 步驟與配對表單全部垂直展開顯得擁擠。
- **涉及檔案**：
  - `apps/macos/Sources/ShareScreenApp/WorkspaceView.swift`、`WorkspaceChrome.swift`
  - `apps/macos/Sources/ShareScreenApp/WorkspaceSessionCard.swift`
  - `apps/macos/Sources/ShareScreenApp/WorkspaceSetupCard.swift`
  - `apps/macos/Sources/ShareScreenApp/WorkspaceSettingsTab.swift`
  - `apps/macos/Sources/ShareScreenApp/Devices.swift`
- **實作細節**：
  1. **側邊欄精簡為 3 頁（雙端一致，`⌘1–3` / `Ctrl+1–3`）**：
     - **首頁（連線與裝置）**：頂部 `ConnectionDiagram`（附即時畫質／有線或 Wi-Fi 膠囊）＋ 已配對裝置卡片列（右上角 `+ 配對新電腦` / `顯示配對碼`）＋ 精簡主操作卡（1 顆主按鈕、各自顯示／延伸桌面雙選卡、快速傳檔區）＋ 精簡排列預覽（點一下跳「螢幕」頁）。
     - **螢幕**：全幅內嵌互動式 `ArrangeView` 與右側 Inspector（Task 4.3）。
     - **設定**：一般、鍵鼠、畫質預設、權限，以及最底部的「連線診斷」入口（取代獨立「診斷」分頁與「連線詳情」視窗）。
  2. **`SetupCard` 精靈化與設定頁瘦身**：
     - 已完成的前置步驟自動收合為單行綠色摘要，僅展開「目前這一步」。
     - 首頁 `SessionCard` 移除重複的速度折疊區與權限開關；檔案傳輸移到首頁快速區與選單列。
     - 畫質設定改為 3 個白話情境預設（`平衡 1080p30` / `流暢 1080p60` / `銳利 1440p·4K`），編碼器／4:4:4／120fps／自適應碼率收進折疊的「進階影像選項」。
     - 連線自動化合併為單一 3 段選單（`手動連線` / `自動重連` / `自動重連並恢復上次狀態`）；「邊緣防誤觸」預設開啟角落與全螢幕阻擋並精簡呈現。
- **驗收條件**：
  - SwiftUI 預覽與 `SHARESCREEN_UI_TAB` 各分頁檢查無排版溢出，相關 UI 狀態測試全數通過。

### Task 4.3：「螢幕」分頁內嵌互動式 `ArrangeView` 與右側 Inspector
- **現況問題**：調整螢幕排列必須另開獨立視窗 `arrange`，與選接收螢幕、調延伸畫質割裂。
- **涉及檔案**：
  - `apps/macos/Sources/ShareScreenApp/WorkspaceView.swift`
  - `apps/macos/Sources/ShareScreenApp/ShareScreenApp.swift`（`ArrangeView` 抽成獨立檔 `ArrangementCanvasView.swift`）
- **實作細節**：
  1. 將 `ArrangeView` 直接內嵌進「螢幕」分頁作為主要互動畫布，移除獨立的 `arrange` 視窗（選單列「排列螢幕」直接切換主視窗至「螢幕」分頁；整個 Mac App 只保留主視窗 + MenuBar Popover）。
  2. 畫布右側（寬度不足時自動折疊至下方）新增 **螢幕 Inspector 面板**：顯示所選螢幕名稱（可直接編輯）、系統來源（Mac／Windows）、邏輯尺寸與縮放、一鍵「設為延伸桌面目標」、以及延伸畫質快捷選單（1080p/1440p/4K、30/60fps）。
  3. 畫布視覺升級：
     - 用不同色相與角落系統圖示（Apple / Windows）區分兩台電腦的螢幕。
     - 延伸使用中的目標螢幕加上動態高亮邊框與編碼標籤。
     - 縫隙警告的「貼齊此邊」按鈕直接浮在縫隙中點旁。
     - 控制中時，在畫布上以柔和圓點標示目前游標所在的螢幕位置（由 `telemetry` 節流更新，不觸發全頁重繪）。
- **驗收條件**：
  - 既有排列拖曳、磁性吸附、套用／取消、縫隙貼齊測試全數通過。

### Task 4.4：`ConnectionDiagram` 即時畫質膠囊與 `MenuBarExtra(.window)` Popover 化
- **涉及檔案**：
  - `apps/macos/Sources/ShareScreenApp/WorkspaceChrome.swift`
  - `apps/macos/Sources/ShareScreenApp/MenuBarView.swift`
  - `apps/macos/Sources/ShareScreenApp/ShareScreenApp.swift`
- **實作細節**：
  1. `ConnectionDiagram` 中央連線區在延伸桌面啟用時顯示即時膠囊標籤（例如 `有線 · 2 ms · 1080p60 HEVC`），點擊膠囊可直接開啟「連線詳情」。
  2. 將 `MenuBarExtra` 升級為 `.menuBarExtraStyle(.window)`（Popover 寬度 ~300 pt）：
     - 頂部：連線狀態燈號 + 裝置名稱 + 一鍵開始／停止控制按鈕。
     - 中間：分段切換「各自顯示 / 延伸桌面」+ 剪貼簿同步開關 + 速度預設（慢／標準／快）。
     - 拖放區：可直接把檔案拖進 Popover 立即傳送給對方。
     - 底部：開啟工作區、排列螢幕、檢查更新、結束。
- **驗收條件**：
  - `MenuBarView` 所有動作與鍵盤可存取性正常，不影響首次啟動開啟工作區邏輯。

### Task 4.5：關鍵 UX 細節打磨（檔案另存、`ReceiverCard`、診斷視窗合併與白話文案）
- **涉及檔案**：
  - `apps/macos/Sources/ShareScreenApp/FileTransfer.swift`
  - `apps/macos/Sources/ShareScreenApp/ReceiverCard.swift`
  - `apps/macos/Sources/ShareScreenApp/ConnectionStatusView.swift`、`WorkspaceDiagnostics.swift`、`WorkspaceView.swift`
- **實作細節**：
  1. **檔案傳輸體驗（`FileTransfer.swift`）**：
     - `NSSavePanel` 預設檔名改用已淨化的 `item.displayName`（取代寫死的 `"ShareScreen.bin"`），檔案大小改以 `ByteCountFormatter` 顯示。
     - 拖放區加入 `isTargeted` 高亮虛線框回饋；將阻塞式 `NSAlert().runModal()` 改為 SwiftUI `.confirmationDialog` 或非阻塞 inline 確認列。
  2. **接收端卡片（`ReceiverCard.swift`）**：
     - 已配對裝置 Picker 與確認對話框優先顯示 `deviceProfiles` 自訂裝置名稱（無名稱才退回短雜湊），並將「撤銷配對」自「開始共享」旁移出至「裝置」頁防誤觸。
     - `PairingCodeView` 的 6 位配對碼改為 `XXX XXX` 分組顯示，附一鍵複製按鈕與 120 秒倒數進度條。
  3. **診斷入口收斂**：
     - 將獨立視窗 `ConnectionStatusView` 的完整量測與網路介面卡片整合進主視窗「診斷」分頁（4 格 KPI 卡片＋異常燈號＋可折疊技術細項）；頂部狀態膠囊點擊直接切換至「診斷」分頁，消除雙視窗重複與風格割裂。
  4. **極簡文案瘦身與彈窗／按鈕一致性**：
     - 全面清理 `WorkspaceSettingsTab.swift`、`WorkspaceSessionCard.swift`、`WorkspaceSetupCard.swift`、`ArrangementCard` 與 Windows `manager.cpp` 的常駐長段 `Hint`：嚴格遵守第 0 節「極簡文案 4 原則」，將技術上限與免責說明移入 `?` Tooltip 或觸發錯誤時才顯示，主畫面只留「短標題＋一句白話副標」。
     - 主畫面錯誤與狀態一律採「一句結果＋明確下一步」白話短句，底層技術代碼與原始狀態收進「技術細節」展開區。
     - 修正 `FileTransfer.swift` 確認對話框按鈕順序（依 macOS HIG 主動動作在右、取消在左，避免按 Return 誤取消），並補齊 `ReceiverCard.swift` `confirmationDialog` 的明確 `取消` 按鈕。
     - 統一所有視窗套用新版主題（修正 `ShareScreenApp.swift` 中 `arrange` 視窗遺漏 `WorkspaceTheme` 與 `.defaultSize(width: 760)` 小於 `minWidth: 860` 的問題），並將 `alertMessage` 綁定移至主工作區避免內嵌 `ArrangeView` 後漏顯示警告。
- **驗收條件**：
  - `swift test` 與 `swift-format` 全數通過。

---

## 6. Phase 5：Windows 管理視窗重構與雙端對齊

### Task 5.1：拆分 `manager.cpp` 並導入 Stack/Flex Layout Helper
- **現況問題**：`crates/sharescreen-windows/native/manager.cpp` 達 1,383 行，手算絕對像素座標難以維護。
- **涉及檔案**：
  - `crates/sharescreen-windows/native/manager.cpp`
  - 新增 `manager_layout.hpp`、`manager_rpc.hpp`、`manager_theme.hpp`
- **實作細節**：
  1. 抽離 `manager_rpc.hpp` 處理 JSON 指令呼叫、解析與狀態快取。
  2. 抽離 `manager_layout.hpp` 提供簡易垂直／水平流式排版（`VStack` / `HStack` + padding / gap + DPI 縮放），取代手寫 `SET_GENERAL=104, SET_INPUT=300...` 硬編碼座標。
  3. 抽離 `manager_theme.hpp` 管理亮暗主題畫刷、DWM 標題列屬性與 owner-draw 控制項繪製。
- **驗收條件**：
  - Windows 交叉編譯（`scripts/make_windows.sh`）與原生 C++ 測試（`workspace.cpp` 等）全部通過，不同 DPI（100% / 125% / 150%）無裁切重疊。

### Task 5.2：狀態更新改由 Rust 事件推送（取代 1 秒輪詢）
- **現況問題**：`manager.cpp` 目前以 `SetTimer(h, 1, 1000, nullptr)` 每秒輪詢一次完整 JSON 狀態，平時有固定空轉，且配對／連線／停止狀態回饋最多延遲 1 秒。
- **涉及檔案**：
  - `crates/sharescreen-windows/src/manager.rs`
  - `crates/sharescreen-windows/native/manager.cpp`
- **實作細節**：
  - 在 Rust 狀態機變更時呼叫註冊的回呼，透過 `PostMessageW(hwnd, WM_APP_STATE_CHANGED, 0, 0)` 通知 Win32 視窗即時 `refresh()`；背景定時器退為低頻保底（例如每 5 秒僅在診斷頁開啟時刷新指標）。
- **驗收條件**：
  - Windows 交叉編譯與單元測試通過，確認無跨執行緒直接操作 HWND。

### Task 5.3：對齊新版雙主題色票、頂部緊急停止列、首頁瘦身與 `controller.cpp` 體驗統一
- **現況問題**：Windows 端缺少與 Mac 一致的頂部紅色緊急停止鍵；「裝置」頁用下拉選單而非卡片；「傳送檔案」先確認再選檔；`controller.cpp` 前景控制視窗仍為白底系統色。
- **涉及檔案**：
  - `crates/sharescreen-windows/native/manager.cpp`、`manager_theme.hpp`、`controller.cpp`
  - `crates/sharescreen-windows/native/workspace_ui.hpp`
- **實作細節**：
  1. 讀取 Windows 系統深淺色登錄檔（`AppsUseLightTheme`）並監聽 `WM_SETTINGCHANGE`，搭配 `WorkspaceUI` 新版 Light／Dark 色票自動切換（High Contrast 維持最高優先權）。（2026-12-31 已撤回：兩端改用單一深色柔霧青色票，不再跟隨系統深淺色，見 `docs/UI_GUIDELINES.md` 第 4 節。）
  2. 頂部工具列比照 Mac 加入固定狀態膠囊與紅色「停止共享／停止控制」按鈕；側邊欄同步精簡為 3 頁（首頁／螢幕／設定），首頁與 Mac 維持完全一致的對等裝置卡片與檔案拖放區。
  3. 修正 `manager.cpp:1231` 分享確認 `MessageBoxW` 字串中的 `\\n` 誤寫；修正 `manager.cpp:1257` 傳送檔案流程為「先選檔、再以實際檔名與大小確認」。
  4. 前景控制視窗（`controller.cpp`）套用雙主題色票，頂部新增「收合為右側邊緣（F8）」按鈕；4 像素藍邊若因 Windows 拒絕自動前景切換而未進入，短暫高光閃動並提示點擊藍邊啟用。
- **驗收條件**：
  - Windows 交叉建置與分發檢查（`scripts/check_distribution.py`）通過。

---

## 7. Phase 6：SSDLC 安全測試、實機驗收清單重整與全量驗證

### Task 6.1：協定與影像封包安全邊界測試 + C++ 靜態檢查
- **實作細節**：
  1. 為 `crates/sharescreen-protocol`（frame decoder）與 `crates/sharescreen-session/src/video.rs`（`validate_packet` / `SSVIDEO1` header）新增結構化畸形輸入／屬性測試（涵蓋超長長度、截斷 NALU、非法 UTF-8、極端解析度與亂序序號），確保零 panic、零 OOM。
  2. 在 `scripts/verify.sh` 針對可於 macOS 執行的無 Windows header C++ 單元測試（如 `aspect_fit.cpp`、`cursor_overlay.cpp`、`edge_route.cpp`）開啟 `-fsanitize=address,undefined` 執行，提早抓出越界與未定義行為。
  3. 核對 `deny.toml` 與 `docs/THREAT_MODEL.md` 皆與 0.15 新功能（串流檔案傳輸、自動圖片轉碼、平行探測）同步。
- **驗收條件**：`cargo test`、ASan/UBSan C++ 測試與 `cargo deny check`（若已安裝）全數通過。

### Task 6.2：精簡 `HARDWARE_ACCEPTANCE.md` 並加入 0.15 驗收與量測項
- **實作細節**：
  1. 將 `docs/HARDWARE_ACCEPTANCE.md` 整理為「版本無關的核心回歸矩陣」＋「0.15 新增驗收項」：
     - **安全性必測（P0）**：按住按鍵拔線 3 秒內釋放、終止 worker 由 guardian 釋放、鎖定 Windows 解鎖無殘留、緊急停止。
     - **影像與編碼基準（Phase 2）**：記錄 1080p60 / 1440p60 下 Full-Range、HEVC 4:4:4（有線）、`FLIP_DISCARD` 與舊版的實測送出 FPS、呈現 FPS、位元率、CPU/GPU 佔用與文字清晰度對照；記錄 Windows → Mac DXGI 擷取的實測 FPS 與 CPU 佔用。
     - **前端與日常體驗（Phase 3–5）**：Light/Dark 主題、內嵌排列畫布與 Inspector、MenuBar Popover 拖曳傳檔、跨螢幕游標漣漪與 HUD。
- **驗收條件**：文件結構清楚、無引用已刪除功能。

### Task 6.3：全量自動化驗證與收尾
- **執行指令**：
  1. `bash scripts/verify.sh`（格式、clippy、Rust 測試、Swift 測試、可選 `cargo deny`）
  2. `bash scripts/build_all.sh`（全量建置 Windows EXE + Mac App + DMG + `SHA256SUMS` 與 `verification.json` 核對；不依賴付費簽章憑證）
- **收尾項目**：
  - 更新 `CHANGELOG.md`「未發佈」區塊，所有未經雙機實測項目明確標註「尚未實機驗收」。
  - 在本文件第 1 節勾選已完成項目，並向使用者回報「可立即進行實機驗收的步驟清單」。
