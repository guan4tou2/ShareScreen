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

---

## 1. 執行總進度表

- [ ] **Phase 1：架構底座與協定解耦**
  - [x] Task 1.1：延伸桌面改為能力協商（移除嚴格版號鎖定）（已建置驗證，待實機）
  - [x] Task 1.2：Mac `AppState` 狀態 Enum 化與子 Store 拆分（已建置驗證，待實機）
  - [x] Task 1.3：`RemoteInputController.swift` 責任拆檔（已建置驗證，待實機）
  - [ ] Task 1.4：輸入熱路徑改用定型 C Struct FFI（移除每事件 JSON 編解碼）
  - [ ] Task 1.5：重連改採 Happy Eyeballs 平行探測（有線優先搶跑）與對端裝置名稱同步
- [ ] **Phase 2：影像畫質、編碼與低延遲速度升級**
  - [ ] Task 2.1：Mac 零拷貝 Annex-B 轉換 + `VTCompressionSession` 參數與長 GOP 優化
  - [ ] Task 2.2：文字清晰度升級（Full-Range／有線 HEVC 4:4:4、動態比例、HiDPI 與 HEVC flush 優化）
  - [ ] Task 2.3：Windows 接收端改用 `FLIP_DISCARD` Child HWND + 低延遲呈現（保留 GDI fallback）
  - [ ] Task 2.4：Windows → Mac 反向分享改為 DXGI Desktop Duplication + GPU NV12 + 硬體 MFT
  - [ ] Task 2.5：傳輸層調優（`TCP_NODELAY`／有界緩衝）與高靈敏度 `RateControl`
- [ ] **Phase 3：產品功能與心智模型收斂**
  - [ ] Task 3.1：收斂控制模式心智模型（主控／接收 + 連線後能力開關）
  - [ ] Task 3.2：剪貼簿圖片自動轉碼（TIFF/DIB → PNG）與串流化多檔傳輸
  - [ ] Task 3.3：跨螢幕游標落點漣漪（Cursor Ripple）與輕量狀態 HUD
- [ ] **Phase 4：前端設計重構 — 設計系統與 Mac SwiftUI**
  - [ ] Task 4.1：升級雙端語意化 Design Token 與 Light／Dark 雙主題
  - [ ] Task 4.2：重整 5 分頁 IA 與 `SessionCard` 瘦身
  - [ ] Task 4.3：「螢幕」分頁內嵌互動式 `ArrangeView` 與右側 Inspector
  - [ ] Task 4.4：`ConnectionDiagram` 即時畫質膠囊與 `MenuBarExtra(.window)` Popover 化
- [ ] **Phase 5：Windows 管理視窗重構與雙端對齊**
  - [ ] Task 5.1：拆分 `manager.cpp` 並導入 Stack/Flex Layout Helper（消除硬編碼座標）
  - [ ] Task 5.2：狀態更新改由 Rust 事件推送（取代 1 秒輪詢）
  - [ ] Task 5.3：對齊新版雙主題色票、頂部緊急停止列、首頁瘦身與 `layout_editor.hpp` 視覺統一
- [ ] **Phase 6：SSDLC 安全測試、實機驗收清單重整與全量驗證**
  - [ ] Task 6.1：補齊協定與影像封包 Fuzzing / 屬性測試，以及 C++ 原生測試編譯靜態檢查
  - [ ] Task 6.2：精簡 `HARDWARE_ACCEPTANCE.md` 為常駐回歸矩陣並加入 0.15 畫質／延遲驗收項
  - [ ] Task 6.3：執行 `scripts/verify.sh` 與 `scripts/build_all.sh` 並更新文件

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
  2. **有線 HEVC 4:4:4 文字銳利模式（選配／能力協商）**：
     - 在設定新增「文字銳利模式（4:4:4，有線建議）」，當雙端皆宣告支援 `hevc_444` 且為有線直連時，Mac 端擷取 `kCVPixelFormatType_32BGRA` / `444` 並以 `kVTProfileLevel_HEVC_Main444_AutoLevel` 編碼，Windows 端探測硬體解碼支援後啟用（不支援則無縫回退 4:2:0 Full-Range）。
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
  1. **DXGI Desktop Duplication 擷取**：
     - 實作 `DxgiCapturer`（`IDXGIOutput1::DuplicateOutput`），綁定目標螢幕。畫面無變化時直接跳過編碼（節省頻寬與 CPU）；若遇到 `DXGI_ERROR_ACCESS_LOST`（解析度變化／桌面切換）自動重建或安全回報不可用。
     - 保留既有 GDI 路徑作為不支援 Desktop Duplication 時的 fallback。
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
  2. **快降慢升自適應**：
     - `RateControl` 取樣週期縮短為 500 ms；當 `queueMS > 25` 或 `writeMS > frameMS * 0.5` 連續 2 次（1 秒內）即降碼率 25%–30%；恢復時維持穩定探測（每次 +10%）。
     - `DisplayStreamEngine.adapt(...)` 調整 `AverageBitRate` 時同步更新 `DataRateLimits`。
- **驗收條件**：
  - `QualityTests` 擴充模擬 Wi-Fi 突發擁塞與恢復情境，驗證 1 秒內降速、恢復平滑無震盪。

---

## 4. Phase 3：產品功能與心智模型收斂

### Task 3.1：收斂控制模式心智模型
- **背景問題**：目前同時暴露「正向控制」、「讓對方控制本機（斷線交換）」、「接受控制角色」、「雙向鍵鼠（DeskGrant）」、「共用游標（`sharedPeerInput`）」與「僅剪貼簿」，概念重疊。
- **實作細節**：
  1. 明確區分兩層概念：
     - **連線角色**（連線前）：「主動連線（控制端）」vs「等待連線（接收端）」。
     - **工作區能力**（連線後）：跨螢幕鍵鼠（可勾選「雙向共用游標」）、延伸桌面、剪貼簿與傳檔。
  2. 將 `sharedPeerInput` 提升為主要雙向鍵鼠開關；舊版需中斷連線的「讓對方控制本機」從首頁主操作排移至「更多動作（`...`）」選單，避免與雙向鍵鼠混淆。
  3. 同步更新 `docs/SPEC.md` 與 `docs/QUICK_START.md` 的術語對照。
- **驗收條件**：
  - Swift `WorkspacePresentationTests` / `SessionRolesTests` 更新並通過；不破壞舊版對端協定相容性。

### Task 3.2：剪貼簿圖片自動轉碼與串流化多檔傳輸
- **背景問題**：非 PNG 圖片（macOS 截圖 TIFF、Windows DIB）無法同步；檔案傳輸上限 16 MiB、全放記憶體、接收端只保留最新一份且入口藏在設定頁。
- **實作細節**：
  1. **圖片轉碼**：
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
  2. Mac 端 `WorkspacePalette` 改用動態 `NSColor(name:dynamicProvider:)` 自動跟隨系統外觀，側邊欄背景搭配輕量 `.ultraThinMaterial`。
  3. 維持高對比度無障礙（WCAG AA 以上）與系統 High Contrast 覆寫邏輯。
- **驗收條件**：
  - 執行 `python3 scripts/workspace_ui.py` 重新生成雙端標頭並通過現有 `WorkspacePresentationTests` 與 `workspace_ui` 測試。

### Task 4.2：重整 5 分頁資訊架構與 `SessionCard` 瘦身
- **現況問題**：`SessionCard` 塞入超過 12 種元素；首頁與「螢幕」分頁重複渲染完整卡片；「僅剪貼簿」藏在診斷頁；傳檔藏在設定頁。
- **涉及檔案**：
  - `apps/macos/Sources/ShareScreenApp/WorkspaceView.swift`
  - `apps/macos/Sources/ShareScreenApp/WorkspaceSessionCard.swift`
  - `apps/macos/Sources/ShareScreenApp/WorkspaceSettingsTab.swift`
  - `apps/macos/Sources/ShareScreenApp/Devices.swift`
- **實作細節**：
  1. **首頁（Workspace）**：
     - 頂部：`ConnectionDiagram`（附即時畫質／連線膠囊）。
     - 情境橫幅區（有事件才出現）：異常提示（`IssueBanner`）、對方排列提議、對方雙向鍵鼠請求、Windows 更新通知。
     - 主操作卡（瘦身後的 `SessionCard`）：只保留 **1 個主按鈕（開始／停止控制）**、**顯示模式雙選卡（各自顯示／延伸桌面）**、**快速剪貼簿與傳檔膠囊區**；次要操作（中斷連線、舊版反向控制、開啟雙向授權）收進右上角 `...` 選單。
     - 底部：精簡版 `ScreenMapPreview`（點一下直接跳到「螢幕」分頁）。
  2. **移除重複與歸位**：
     - 「螢幕」分頁不再重複渲染 `SessionCard`。
     - 「僅剪貼簿」連線選項從「診斷 → 除錯」移到「裝置」頁各裝置設定中。
     - 檔案傳輸從「設定」頁移到首頁快速區與選單列（設定頁只留剪貼簿同步與 PNG 開關）。
- **驗收條件**：
  - SwiftUI 預覽與 `SHARESCREEN_UI_TAB` 各分頁檢查無排版溢出，相關 UI 狀態測試全數通過。

### Task 4.3：「螢幕」分頁內嵌互動式 `ArrangeView` 與右側 Inspector
- **現況問題**：調整螢幕排列必須另開獨立視窗 `arrange`，與選接收螢幕、調延伸畫質割裂。
- **涉及檔案**：
  - `apps/macos/Sources/ShareScreenApp/WorkspaceView.swift`
  - `apps/macos/Sources/ShareScreenApp/ShareScreenApp.swift`（`ArrangeView` 抽成獨立檔 `ArrangementCanvasView.swift`）
- **實作細節**：
  1. 將 `ArrangeView` 直接內嵌進「螢幕」分頁作為主要互動畫布（保留 `arrange` 視窗作為選單列快捷開啟入口或直接切換主視窗至「螢幕」分頁）。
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

### Task 5.3：對齊新版雙主題色票、頂部緊急停止列、首頁瘦身與 `layout_editor.hpp` 視覺統一
- **現況問題**：Windows 端缺少與 Mac 一致的頂部紅色緊急停止鍵；「裝置」頁用下拉選單而非卡片；`layout_editor.hpp` 仍為傳統白底系統色，缺乏暗色主題與綠色可跨越邊線；「僅剪貼簿」與檔案入口位置與 Mac 不一致。
- **涉及檔案**：
  - `crates/sharescreen-windows/native/manager.cpp`、`manager_theme.hpp`、`layout_editor.hpp`
  - `crates/sharescreen-windows/native/workspace_ui.hpp`
- **實作細節**：
  1. 讀取 Windows 系統深淺色登錄檔（`AppsUseLightTheme`）並監聽 `WM_SETTINGCHANGE`，搭配 `WorkspaceUI` 新版 Light／Dark 色票自動切換（High Contrast 維持最高優先權）。
  2. 頂部工具列比照 Mac 加入固定狀態膠囊與紅色「停止共享／停止控制」按鈕；將「僅剪貼簿」移入「裝置」頁設定，首頁與 Mac 維持完全一致的資訊結構。
  3. 升級 `layout_editor.hpp`：套用同步的 Light／Dark 畫布色票、繪製綠色可跨越邊線與箭頭、以不同色相區分 Mac／Windows 螢幕，並顯示縫隙提示。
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
