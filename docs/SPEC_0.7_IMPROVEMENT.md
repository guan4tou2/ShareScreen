# ShareScreen 0.7 改善規格書

狀態：草案，2026-11-26。基線：VERSION 0.6.6（Mac 0.6.6-dev／Windows 0.6.5）。
本文件補充 [SPEC.md](SPEC.md)，不取代其中 F01–F14。本文件只定義 0.7 的改善需求、驗收條件與順序。

## 1. 基線

| 項目 | 現況 | 來源 |
|---|---|---|
| 程式碼 | 約 24,900 行：Rust 6 個 crate、Swift 31 個來源檔 4,011 行、C++ 接收器／管理視窗 | 本次統計 |
| 自動化測試 | 128 Rust／138 Swift／5 封裝流程 | 10/30 實機紀錄；本次未重跑 |
| 版本控制 | 專案目錄不是 git repository | 本次查證 |
| CI | `.github/workflows/ci.yml` 存在，從未執行 | README |
| 簽章 | Mac ad-hoc、Windows 無 Authenticode | README |
| 未結缺陷 | Mac↔Mac 延伸畫面跳回或卡住；0.6.4、0.6.5 兩次修正實機失敗，0.6.6 待測 | hardware-runs/2026-10-30.md |
| 未結需求 | Mac 延伸獨立游標速度；跨 OS 剪貼簿 | 同上 |

## 2. 問題清單

### P0-1 沒有版本控制

專案有 `.gitignore` 與 CI 設定，但沒有 `.git`。0.6.4 至 0.6.6 新增後又刪除 `CursorWarpCompensation` 與 `ExtensionPointerMotion`，被刪除的程式碼已無法取回。任何誤刪或錯誤修改都不可逆。

### P0-2 Mac 延伸畫面有兩套幾何

- `DisplayStreamEngine.swift:56` 把虛擬螢幕放在所有實體螢幕右側 +4096 點。macOS 的原生排列因此和使用者保存的邏輯排列無關。
- `RemoteInputController.swift:301-313` 在每一次 Mac↔Mac 跨越時呼叫 `CGWarpMouseCursorPosition`，再用 `PointerHandoffBarrier` 過濾舊事件。
- macOS 自己也會在原生相鄰邊讓游標跨入虛擬螢幕。原生跨越位置和邏輯跨越位置不同時，程式必須猜測事件屬於哪一邊。

推論（尚未確認）：這個雙重幾何極可能是「跳回 Mac」與「卡在邊界」的共同來源。三個版本的修正都在處理 warp 的副作用，沒有移除 warp 的需要。

### P0-3 缺少可重播的輸入證據

三次根因假設都靠使用者口頭回報驗證。每一輪需要封裝、重新授權 TCC、雙機更新，約 30–60 分鐘。診斷規則禁止記錄座標，所以失敗現場沒有資料可分析。

### P1-1 影像管線成本過高

- 每一幀都是 IDR（`MaxKeyFrameInterval=1`），平均位元率 48 Mbps。
- 更正（2026-11-26）：初版寫「影像訊框是 JSON 加 base64」，這是錯的。實際傳輸是 `video.rs` 的二進位格式（magic `SSVIDEO1`、定長 header、H.264 Annex B）。`frames.rs:342` 的 base64 只屬於保留給模擬的 `VideoMsg` 型別。
- Windows 接收器在 CPU 把 NV12 轉 BGRA，再用 GDI `StretchDIBits` 繪製。
- 結果：固定 1080p30，Wi-Fi 與 60fps 目標無法驗收。

### P1-2 輸入路徑每個事件做兩次 JSON 轉換

`SessionBridge.swift:102` 把 `[String:Any]` 轉成 JSON 字串，再經 C ABI 交給 Rust 解析。這個動作在 event tap 回呼內執行。現有 `moveMeanMS` 指標可量測成本；目前沒有超標證據，優先度低於 P0。

### P1-3 文件是變更流水帳

- `SPEC.md` 標題寫 0.5，內容到 0.6.0。
- `ARCHITECTURE.md` 的 0.6.3、0.6.4 兩節描述已刪除的設計。
- `README.md` 前 5 段是版本歷史，讀者找不到目前狀態。
- `PROTOCOL.md` 標 0.1；Cargo workspace 版本 0.1.0；`VERSION` 是 0.6.6。
- `sharescreen-macos/Cargo.toml` 的說明提到 Flutter，專案沒有 Flutter。

### P1-4 安全相關項目沒有實機驗收

F09 失效復原、guardian 鎖定後釋放按鍵、拔線與睡眠復原從 0.4 起一直標「待實機」。同期間功能從 0.4 推進到 0.6.6。安全護欄只有 loopback 與 recorder 測試。

### P1-5 Swift 程式碼可讀性與可測性

- `RemoteInputController.process` 單一函式 170 行，混合 tap 復原、安全輸入、游標路由、拖曳、鍵盤、捲動 6 種責任。
- `AppState.swift` 868 行。
- 46 行超過 200 字元，多個敘述用分號擠在同一行。
- 路由邏輯直接依賴 `CGEvent`，無法用錄製的事件重播測試。

### P2 其他

| 編號 | 問題 |
|---|---|
| P2-1 | ad-hoc 簽章讓每個新版都要重新授予輔助使用與螢幕錄製權限 |
| P2-2 | LLVM-MinGW 預設路徑在 `/private/tmp`，10/30 已被系統清除一次 |
| P2-3 | 根目錄有無關檔案 `mitm_mcp_traffic.db`；`dist/SHA256SUMS.txt` 是 10/16 的舊檔 |
| P2-4 | Rust 有 40 個 `extern "C"` 函式，`catch_unwind` 只出現 3 處；panic 跨 FFI 的防護範圍尚未確認 |
| P2-5 | Windows 原生 MSVC 測試從未執行，只做過交叉編譯 |

## 3. 需求

### R1 版本控制與 CI（對應 P0-1、P2-5）

1. 在專案根目錄建立 git repository。
2. 首次 commit 前把 `mitm_mcp_traffic.db` 移出專案。
3. 以目前狀態建立 tag `v0.6.6-dev`。
4. 推送到私有 remote，讓 `ci.yml` 的 macOS 與 Windows job 各執行一次。
5. Cargo workspace 版本從 `VERSION` 讀取，或由 `build_all.sh` 檢查兩者一致。

驗收：`git log` 有 commit；CI 兩個 job 都是綠燈；Windows job 執行 `cargo test --workspace --exclude sharescreen-macos` 並通過。

### R2 輸入軌跡錄製與重播（對應 P0-3、P1-5）

1. 新增預設關閉的「除錯錄製」開關。使用者每次手動開啟，60 秒後自動關閉。
2. 錄製內容：事件類型、timestamp、location、delta、當下 surface ID、路由決策、是否 warp。不錄製鍵碼與按鍵內容。
3. 錄製檔只寫入本機 Application Support，最多 10,000 筆，不經網路傳送。
4. 把路由判斷從 `RemoteInputController.process` 抽成純函式 `PointerRouter.step(state, sample) -> decision`，輸入不含 `CGEvent`。
5. 測試可載入錄製檔並重播，斷言沒有「跨越後 200 ms 內回到來源 surface」的決策。

本需求修改現行「診斷不記錄座標」規則，需要使用者同意後才實作。

驗收：使用者重現一次跳回，錄製檔進入 `Tests/Fixtures`，對應測試在修正前失敗、修正後通過。

### R3 單一幾何來源（對應 P0-2）

1. 邏輯排列中，虛擬螢幕 block 與某個 Mac 實體 block 有共同邊時，程式用 `CGConfigureDisplayOrigin` 把虛擬螢幕放在該實體螢幕的同一側，並換算相同的偏移。
2. 這種情況下 Mac↔Mac 跨越完全交給 macOS。程式不呼叫 `CGWarpMouseCursorPosition`，不啟用 `PointerHandoffBarrier`。
3. 邏輯排列中兩個 Mac surface 之間隔著 Windows 螢幕時，才保留現有 warp 路徑。
4. 設定原點後讀回 `CGDisplayBounds`。macOS 調整後的位置和預期相差超過 1 點時，程式退回 warp 路徑並在診斷標示。
5. R3 完成後重新評估「Mac 延伸獨立游標速度」；原生跨越下該速度由 macOS 指標設定決定。

前置：先完成 R2，用錄製資料確認推論，再改動路由。

驗收（實機，排列為 Windows 在 Mac 左側、Dell 在上方）：

| 測試 | 次數 | 通過條件 |
|---|---|---|
| Mac↔Dell 慢速與快速往返 | 各 20 次 | 0 次跳回、0 次卡住 |
| Mac 視窗拖到 Dell 再拖回 | 10 次 | 視窗跟隨游標，放開位置正確 |
| Dell→Windows→Mac 連續跨越 | 10 次 | 每次落點在預期螢幕 |
| 主 Mac↔Windows 回歸 | 10 次 | 與 0.6.2 行為相同 |

### R4 安全護欄實機驗收（對應 P1-4）

R3 之前不再新增功能。依下列順序執行並記錄到 `hardware-runs/`：

1. 按住按鍵時拔網路線：3 秒內 Windows 釋放全部按鍵（F09）。
2. 按住按鍵時終止 Windows worker：guardian 釋放按鍵。
3. 按住按鍵時鎖定 Windows：解鎖後沒有殘留按鍵。
4. Mac 睡眠再喚醒：控制不自動恢復。
5. 拔除接收螢幕：接收視窗關閉，輸入回到本機。
6. 緊急快捷鍵 Ctrl＋Option＋Escape：在 Windows 模式與 Mac 模式各測 3 次。

驗收：6 項各有一筆含版本、日期、結果的紀錄。失敗項目建立缺陷，優先於新功能。

### R5 影像管線（對應 P1-1）

分兩步，每步獨立驗收（初版的「二進位影像訊框」已存在，已刪除）：

1. 改用 P-frame。IDR 觸發條件：串流開始、接收端要求、傳送端丟棄影格之後、每 2 秒一次。
2. Windows 接收器改用 D3D11 解碼與呈現，移除 CPU 色彩轉換。GDI 路徑保留作為 fallback。

驗收：

| 指標 | 現況 | 目標 |
|---|---|---|
| 靜態文字畫面平均位元率 | 48 Mbps 目標值 | ≤ 15 Mbps，使用者確認清晰度不退步 |
| 1080p 影格率 | 30 fps | 有線 60 fps，連續 10 分鐘 |
| Windows 解碼＋繪製平均耗時 | 以 0.5.4 診斷量測為基線 | 降低 50% 以上 |
| 丟幀後恢復 | 下一幀 | ≤ 200 ms |

### R6 文件重整（對應 P1-3）

1. `SPEC.md` 只描述目前有效的需求，移除版本敘事。每個 F 編號附狀態：implemented／build-verified／hardware-verified／pending。
2. 新增 `CHANGELOG.md`，把 README、SPEC、ARCHITECTURE 的版本段落搬入。
3. `ARCHITECTURE.md` 只描述目前架構。已撤回的設計移到 `docs/decisions/`，每個決策一個檔案，含假設、結果、撤回原因。
4. `README.md` 前 20 行回答三件事：這是什麼、目前能做什麼、如何安裝。
5. `HARDWARE_ACCEPTANCE.md` 改成一張矩陣：列為驗收項目，欄為最後通過版本、日期、證據連結。
6. 修正 `PROTOCOL.md` 版號與 `sharescreen-macos` 的 crate 說明。

驗收：新讀者只讀 README 與 SPEC 就能列出已驗收與未驗收功能；文件中沒有描述已刪除程式碼的段落。

### R7 開發迭代成本（對應 P2-1、P2-2）

1. 建立本機自簽 code signing 憑證，透過既有 `SHARESCREEN_MAC_SIGN_IDENTITY` 使用。目的：更新版本後 TCC 授權保留。
2. LLVM-MinGW 預設路徑改到 `~/Library/Caches/ShareScreen/toolchains/`；`build_all.sh` 缺少工具鏈時顯示下載位置與 SHA256。
3. 刪除 `dist/SHA256SUMS.txt`；`check_distribution.py` 拒絕 `dist/` 內不在清單的雜湊檔。

驗收：連續安裝兩個版本，第二個版本不需要重新授權輔助使用與螢幕錄製。

### R8 程式碼品質（對應 P1-2、P1-5、P2-4）

1. 導入 `swift-format`，行寬 120，一行一個敘述，加入 `verify.sh`。
2. `process` 拆成：tap 生命週期、指標路由（R2 的 `PointerRouter`）、鍵盤、捲動。
3. `AppState` 依連線、排列、串流、設定拆成 4 個物件。
4. 盤點 40 個 `extern "C"` 函式，每個入口都有 panic 防護，或設定 `panic = "abort"` 並記錄決策。
5. 量測 `moveMeanMS`。平均超過 0.5 ms 時，把 move 事件改成定型 C struct 入口；未超過則不改。

驗收：`verify.sh` 含格式檢查並通過；Swift 來源沒有超過 120 字元的行；單一函式不超過 60 行。

## 4. 順序與估計

| 階段 | 內容 | 估計 | 需要實機 |
|---|---|---|---|
| 0.7.0 | R1、R7 | 0.5 天 | 否（R7 驗收需 1 次安裝） |
| 0.7.1 | R2 | 1–2 天 | 是，重現 1 次 |
| 0.7.2 | R3 | 2–3 天 | 是，完整矩陣 |
| 0.7.3 | R4 | 0.5 天 | 是 |
| 0.7.4 | R6、R8 | 2–3 天 | 否 |
| 0.8.x | R5 兩步 | 4–6 天 | 是，每步 1 次 |

估計以單人加代理協作計算，不含等待實機的時間。

### 0.7.0 進度（2026-11-26）

| 項目 | 狀態 |
|---|---|
| R1.1 git repository、R1.3 tag `v0.6.6-dev` | 完成 |
| R1.2 `mitm_mcp_traffic.db` | 未移動；`.gitignore` 的 `*.db` 已排除，檔案未進入 repository |
| R1.4 CI 執行 | 延後；決定只留本機 git，沒有 remote |
| R1.5 Cargo 版本與 `VERSION` 一致 | 完成；`build_all.sh` 預檢拒絕不一致，有流程測試 |
| R7.1 本機自簽簽章 | 腳本完成（`make_dev_identity.sh`、`SHARESCREEN_MAC_SIGN_LOCAL=1`）；身分建立與權限保留尚未實測 |
| R7.2 工具鏈位置 | 腳本完成；工具鏈本體尚未下載到新位置 |
| R7.3 雜湊檔 | 完成；`check_distribution.py` 產生 `dist/SHA256SUMS` 並拒絕其他 `SHA256SUMS*` |

### 0.7.1 進度（2026-11-26）

| 項目 | 狀態 |
|---|---|
| R2.1 手動開關、60 秒自動停止 | 完成；入口在「連線詳情 → 游標軌跡錄製」，需先啟用鍵鼠控制 |
| R2.2 錄製內容 | 完成；不含鍵碼，有測試檢查檔案內容 |
| R2.3 本機檔案、10,000 筆上限 | 完成；`~/Library/Application Support/ShareScreen/traces/`，權限 0600 |
| R2.4 `PointerRouter.step` 純函式 | 完成；行為未修改 |
| R2.5 重播與 bounce 檢查 | 完成；152 項 Swift 測試通過（原 138 項加 14 項） |
| 實機重現並放入 fixture | 待使用者執行 |

實機步驟：

1. 封裝並安裝含 0.7.1 的 Mac App，啟用鍵鼠控制與 Mac 延伸。
2. 開啟「連線詳情」，按「錄製 60 秒」。
3. 重現 Mac↔Dell 跳回或卡住至少 3 次，按「停止並儲存」。
4. 把 `pointer-trace-*.json` 複製到 `apps/macos/Tests/ShareScreenAppTests/Fixtures/pointer-traces/`。
5. 執行 `swift test --filter PointerTraceTests`；有 bounce 時 `testRecordedTracesReplayWithoutBounces` 會失敗並列出位置。

已知限制：bounce 檢查只涵蓋「跳回」。「卡在邊界」需要看到實際軌跡後再定義判斷條件。

### 0.7.4 進度（2026-11-26）

| 項目 | 狀態 |
|---|---|
| R6.1 `SPEC.md` 只含目前需求、F01–F14 附狀態 | 完成；狀態依 VALIDATION、HARDWARE_ACCEPTANCE、hardware-runs 填寫 |
| R6.2 `CHANGELOG.md` | 完成 |
| R6.3 `ARCHITECTURE.md` 依主題重組、`docs/decisions/` | 完成；4 份決策紀錄 |
| R6.4 `README.md` | 完成 |
| R6.5 `HARDWARE_ACCEPTANCE.md` 矩陣 | 完成；`dist/windows/` 內的副本在下次封裝前是舊版 |
| R6.6 `PROTOCOL.md`、crate 說明 | 完成；協定版本常數確實是 0.1，改為明寫它和 App 版本分開 |
| R8.1 swift-format | 完成；`verify.sh` 與 CI 執行 lint。18 行長字串常值仍超過 120 字元 |
| R8.2 拆分 `process` | 完成；事件分派、tap 生命週期、指標、鍵盤、捲動 |
| R8.3 拆分 `AppState` | 部分完成；1,339 行依領域拆成 7 個檔案（核心 314 行，加上排列、配對、連線、設定、控制、串流六個 extension）。狀態仍在同一個物件；各領域互相呼叫太多，拆成獨立物件需要先定義領域之間的介面並能操作介面驗證 |
| R8.4 FFI panic 防護 | 完成盤點；決策見 `decisions/0004-ffi-panic-policy.md`，不改程式 |
| R8.5 量測 `moveMeanMS` | 待實機 |
| 單一函式不超過 60 行 | 未達成；格式化後仍有 12 個函式超過，主要是 SwiftUI `body` 與 `AppState` |

### 0.7.2 進度（2026-11-26，實際版本 0.7.5–0.7.9）

| 項目 | 狀態 |
|---|---|
| R3.1 虛擬螢幕依排列放置 | 完成（0.7.8）；實機確認 macOS 接受指定位置 |
| R3.2 共同邊緣交給 macOS、不定位 | 完成（0.7.9）；實機 34 次跨越定位 0 次 |
| R3.3 中間隔著 Windows 時保留定位 | 完成；改放在只接觸角落的位置，尚未實機驗收 |
| R3.4 讀回實際位置 | 完成；「連線詳情 → 影像處理」顯示結果 |
| R3.5 重新評估延伸畫面獨立游標速度 | 未做；共同邊緣由 macOS 處理後，這個需求與原生游標衝突，建議取消 |
| 驗收矩陣 | Mac↔Dell 17 次往返、拖曳 4 次、Dell↔Windows 6 次、Mac↔Windows 10 次，軌跡資料全部正常；使用者主觀確認待補 |

實作過程另外找到並修正兩個原規格沒有列出的缺陷：定位後 0.25 秒凍結（0.7.5）與返回 Mac 時的拉回（0.7.7）。細節見 `hardware-runs/2026-11-26.md`。

## 5. 非目標

- 0.7 不實作跨 OS 剪貼簿。建議排在 R5 之後，先做純文字，另寫規格。
- 0.7 不處理正式 Developer ID 公證與 Authenticode；兩者需要付費憑證。
- 0.7 不增加第二個同時串流、原生 4K、音訊。

## 6. 待決事項

| 編號 | 問題 | 影響 |
|---|---|---|
| D1 | 是否同意 R2 在使用者手動開啟時錄製游標座標 | 不同意則 R3 只能繼續靠口頭回報驗收 |
| D2 | git remote 放在哪裡（GitHub 私有庫或僅本機） | 決定 CI 能否執行 |
| D3 | R3 完成後是否保留「Mac 延伸獨立游標速度」需求 | 原生跨越與獨立加速互相衝突 |
| D4 | 剪貼簿同步的範圍（文字／圖片／檔案） | 決定 0.8 之後的規格 |

## 7. 風險

- R3 的推論尚未用資料確認。R2 的錄製結果可能指向其他根因；屆時 R3 需重寫。
- macOS 可能拒絕或調整虛擬螢幕原點。R3 第 4 點的退回路徑處理這個情況。
- `CGVirtualDisplay` 是非公開 API，macOS 更新可能改變行為。
- R5 第 2 步改變「只保留最新 IDR」的丟幀模型，需要重新驗證首幀交易與取消流程。
