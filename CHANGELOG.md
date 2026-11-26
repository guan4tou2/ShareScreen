# 變更紀錄

本檔依版本由新到舊記錄變更與當時的實機結果。目前有效的需求見 [docs/SPEC.md](docs/SPEC.md)，目前架構見 [docs/ARCHITECTURE.md](docs/ARCHITECTURE.md)。逐次實機證據見 [docs/hardware-runs/](docs/hardware-runs/) 與 [docs/VALIDATION.md](docs/VALIDATION.md)。已撤回的設計見 [docs/decisions/](docs/decisions/)。

「實機」一欄只寫使用者或代理實際觀察到的結果。沒有寫的項目代表尚未實機驗收。

## 0.7.8（開發中，2026-11-26）

- 修正：Mac 延伸模式下，虛擬螢幕的原生位置改為依保存的排列決定。接收螢幕在排列中與某個 Mac 螢幕相鄰時，程式要求 macOS 把虛擬螢幕放在同一側、同樣的偏移。兩者不相鄰時，改放在只接觸一個角落的位置。先前固定放在右側 4,096 點外，macOS 會把它拉回貼齊 Mac 右緣。
- 依據：0.7.7 的 Mac 延伸模式軌跡。排列中 Dell 在 Mac 上方，但 macOS 把虛擬螢幕放在 Mac 右側。游標在 Mac 右緣往右推時三次滑進延伸畫面，在延伸畫面左緣往左推時一次滑回 Mac；程式每次都把游標拉回邊緣，但下一筆事件又越過去。這符合 10/21 回報的「Mac 往 Dell 時跳回 Mac 右側」。
- 同一份軌跡中，沿排列邊緣（Mac 上緣 ↔ Dell 下緣）的 5 次往返都正常，定位後 7–8 ms 內接續移動。
- 「連線詳情 → 影像處理」新增一行，顯示 macOS 是否接受了與排列一致的位置。
- 新增 `VirtualDisplayPlacement`（7 項測試）與 `PointerTraceAnalysis.nativeLeaks`；該軌跡（去識別化）收為測試證據。
- 驗證：176 項 Swift 測試通過。
- 實機：尚未驗收。macOS 是否接受指定位置、對齊後原生跨越與程式路由是否互相干擾，都要看下一份軌跡。

## 0.7.7（開發中，2026-11-26）

- 修正：從 Windows 返回 Mac 時，游標先往前移動、再被拉回落點。原因是程式先恢復滑鼠與游標的關聯並歸還前景（約 55–63 ms），之後才定位游標；這段時間 macOS 已經從舊位置移動游標。程式現在先定位、再恢復關聯與前景。
- 依據：0.7.6 的實機軌跡。兩次 Windows → Mac 返回分別被拉回 195 與 422 點。
- 實機確認：0.7.5 的定位後凍結已消失。0.7.4 軌跡每次定位後凍結 256–389 ms；0.7.6 軌跡的四次定位後 1–9 ms 內游標就繼續移動。
- 實機觀察：0.7.4 → 0.7.6 更新後，截圖顯示鍵鼠控制權限已就緒，Mac 延伸模式也能啟用。使用者沒有明說是否重新授權，所以「權限保留」尚未確認。鑰匙圈項目需要再允許一次新簽章。
- 新增 `PointerTraceAnalysis.snapBacks`；0.7.6 軌跡（去識別化）收為測試證據。
- 驗證：165 項 Swift 測試通過。
- 實機（0.7.7，Windows 模式，12 次 Windows → Mac 返回）：凍結 0 次、拉回 0 次。返回後 3–9 ms 內游標接續移動。三次很快又回到 Windows 的片段，手的移動方向都已反轉。該軌跡收為回歸測試。
- 仍未驗收：Mac 延伸模式下的 Mac ↔ 延伸畫面多次往返；在 Mac 右緣推游標的行為。0.7.6 軌跡只有一次往返，樣本太少。
- 已知的小問題：12 次返回中有 1 次，事件處理延遲 29 ms，期間 3 筆移動（共 175 點）被當作交接前的舊事件略過。
- 分析工具修正：`snapBacks` 改為量測游標離開凍結位置的距離；`bounces` 只計入手沒有反向卻又跨回去的情況。

## 0.7.6（開發中，2026-11-26）

Mac 介面重整。功能與 `AppState` 的行為沒有修改；所有原有的操作都保留。

- 工作區第一頁依序回答三件事：設定是否完成、目前使用哪個模式、螢幕如何排列。
- 設定未完成時顯示四步清單（配對、連線、排列、鍵鼠權限），只有目前這一步有說明與按鈕。設定完成後清單收起，改顯示「鍵鼠控制」卡片。
- 顯示模式改為兩個並排的大選項，選取中的一個有標示；無法切到 Mac 延伸模式時，下方直接說明原因並提供對應的按鈕。
- 連線中斷或延伸失敗時，頁面最上方顯示橫幅，附「重試連線」或「重試延伸模式」按鈕。先前只有文字。
- 分頁從兩個改為三個：工作區、設定（名稱、輸入法、速度、權限、版本）、進階（連線位址、配對管理、線材、診斷、手動憑證）。
- 選單列圖示隨狀態改變：未連線、已連線、控制已啟用、正在操作 Windows、需要處理。選單改為「狀態 → 目前最該做的動作 → 模式 → 速度 → 視窗」，模式項目有勾選標示。先前的「Mac 延伸模式」項目只會開啟視窗，現在條件齊備時直接切換。
- 未配對時移除重複的三段配對說明。
- 新增 `WorkspacePresentation`：標題、狀態標籤、選單圖示與步驟清單都由同一個純函式產生，有 9 項測試。`ConnectionView.swift`（442 行）拆成 5 個檔案。
- 驗證：163 項 Swift 測試通過。以暫存設定啟動測試實例，實際檢視了未配對狀態的三個分頁與控制卡片的版面。
- 尚未實際檢視：已連線、控制中、Mac 延伸、錯誤橫幅這些狀態的畫面，以及選單列選單。

## 0.7.5（開發中，2026-11-26）

- 修正：Mac 每次以程式定位游標後，macOS 會在約 0.25 秒內忽略滑鼠移動，游標停在落點，這段期間的移動全部遺失。程式現在在定位後立即重新關聯滑鼠與游標，結束這段抑制期。三個定位點都已處理：螢幕交接、事件擷取復原、停止控制。
- 依據：0.7.4 的實機軌跡（Windows 模式，6 次 Windows → Mac 返回）。每次返回後游標凍結 256–389 ms；其中一次凍結期間遺失 475 點向下位移。
- 新增 `PointerTraceAnalysis.freezes`，並把去識別化的 0.7.4 軌跡收為測試證據。重播該軌跡時，實際 App 的 2,488 個決策與純路由函式完全一致。
- 驗證：154 項 Swift 測試通過。
- 實機：修正後尚未驗收。Mac 延伸模式下的 Mac ↔ 延伸畫面跨越尚未錄到軌跡。

## 0.7.4（開發中，2026-11-26）

- 文件依主題重整；Swift 來源以 swift-format 格式化；`RemoteInputController.process` 與 `AppState` 依責任拆分。行為沒有修改。
- 控制 Windows 時遇到沒有對應的按鍵、修飾鍵或滑鼠中鍵／側鍵，程式改為略過該輸入並提示一次，鍵鼠控制繼續。先前的行為是停止控制並切回本機。按住這類滑鼠按鈕拖曳時，游標仍會移動。
- 滑鼠中鍵仍未傳送到 Windows；協定目前只有左鍵與右鍵。
- 驗證：152 項 Swift 測試通過。這項行為在事件 tap 內，沒有自動化測試。
- 實機：尚未驗收。

## 0.7.1（開發中，2026-11-26）

- `PointerRouter.step` 把一筆移動樣本與目前狀態轉成一個決策，不接觸 CGEvent、系統呼叫或時鐘。`RemoteInputController` 只執行決策的效果。路由判斷只搬移，沒有修改。
- 新增游標軌跡錄製：使用者手動開始，60 秒或 10,000 筆後停止。內容為游標位置、位移、螢幕排列、路由決策與定位完成時間，不含鍵碼、文字或畫面。檔案權限 0600，存在設定資料夾的 traces 子資料夾，不經網路傳送。
- 新增 `PointerTraceAnalysis.replay` 與 `bounces`。放進 `apps/macos/Tests/ShareScreenAppTests/Fixtures/pointer-traces` 的軌跡會成為回歸測試。
- 驗證：152 項 Swift 測試通過（原 138 項加 14 項）。
- 實機：事件 tap、錄製與寫檔尚未在實際 App 執行；重現缺陷的軌跡待使用者錄製。

## 0.7.0（開發中，2026-11-26）

- 建立本機 git repository，基線 tag 為 `v0.6.6-dev`。沒有 remote，CI 尚未執行。
- Cargo workspace 版本跟隨根目錄 `VERSION`；`build_all.sh` 預檢拒絕兩者不一致。
- LLVM-MinGW 預設位置從 `/private/tmp` 改到 `~/Library/Caches/ShareScreen/toolchains/`；缺少時顯示下載來源與 SHA-256。
- `check_distribution.py` 產生 `dist/SHA256SUMS`，並拒絕其他 `SHA256SUMS*` 檔。
- 新增 `scripts/make_dev_identity.sh` 與 `SHARESCREEN_MAC_SIGN_LOCAL=1`，用本機自簽身分簽章，讓新版保留 macOS 權限授權。
- 驗證：128 項 Rust 測試、6 項封裝流程測試通過。
- 尚未驗證：自簽身分匯入鑰匙圈、權限保留、完整封裝。

## 0.6.6（Mac 0.6.6-dev，2026-10-30）

- 使用者驗收否定 0.6.4／0.6.5 的定位回饋假設。本版刪除 `CursorWarpCompensation` 與 `ExtensionPointerMotion`，以及只證明該假設的測試。見 [decisions/0002](docs/decisions/0002-cursor-warp-compensation.md)、[decisions/0001](docs/decisions/0001-extension-pointer-motion.md)。
- Mac 所有 surface 回到 `NativeSurfaceMapping` 的原生位置映射；相對位移只在實際邊界使用。
- `PointerHandoffBarrier` 在每次 Mac 定位後建立時間界線，涵蓋 Mac↔Mac 與 Windows→Mac。普通移動在定位後被消耗；拖曳保留修正後的位置。
- 舊設定欄位 `extension_pointer_gain` 只保存，不生效。Mac 延伸獨立游標速度的需求尚未完成。
- 新增上方 Dell／左側 Windows 幾何與原生原點 1800／5896 的回歸測試。
- 只需更新 Mac；Windows 0.6.5 可沿用。
- 驗證：128 Rust／138 Swift／5 封裝流程通過。
- 實機：Mac 0.6.6 已連上 Windows 0.6.5（RTT 樣本 2.3 ms）。Mac↔Dell 跳回／卡邊尚未重新驗收。

## 0.6.5（2026-10-30）

- Windows 鍵盤編碼：掃描碼路徑原本只依 E0 前綴設延伸旗標，現在同時保留 VK 身分所需的延伸旗標。涵蓋方向鍵與導覽鍵的按下／放開，真正的數字鍵盤不加延伸旗標。
- Mac 納入 0.6.4 的定位位移候選。
- 修正建置環境：macOS 27 上 release 巨集依賴載入失敗（[rust-lang/rust#157750](https://github.com/rust-lang/rust/issues/157750)），在 `Cargo.toml` 加入 `profile.release.build-override strip = "none"`。
- 實機：使用者確認 Windows 方向鍵與 Shift 選取正常，不再輸出數字。Num Lock 開／關各情況未另行確認。Mac↔Dell 仍跳回或卡住，跨 Windows 或返回有問題。
- 目前不支援 Mac ↔ Windows 剪貼簿同步。

## 0.6.4（2026-10-21）

- 候選：`CursorWarpCompensation` 在定位前讀取原生位置，定位後記錄差值，並從之後的相對事件扣除。見 [decisions/0002](docs/decisions/0002-cursor-warp-compensation.md)。
- 只需更新 Mac。
- 實機：0.6.5 測試時使用者回報仍跳回或卡住；本候選於 0.6.6 撤回。

## 0.6.3（2026-10-21）

- `ForegroundLease` 在接管前景前暫時隱藏可見的一般視窗，返回時還原。
- 候選：Mac 延伸獨立游標速度 `extension_pointer_gain`（0.5–3×，預設 1.5×）。見 [decisions/0001](docs/decisions/0001-extension-pointer-motion.md)。
- 實機：使用者確認管理視窗不再跳出。Mac 往 Dell 時跳回 Mac 右側，拖曳與往返未通過。

## 0.6.2（2026-10-16 至 10-21）

- `PointerHandoffBarrier`：Windows→Mac 定位成功後記下單調時鐘界線，略過時間戳較早的移動事件。沒有固定冷卻時間。
- `DisplayInventoryGate`：顯示器重配置回呼只增加 revision；事件 tap 在 revision 變更時才重新核對實體螢幕。
- 相同狀態不再重複發布介面更新。
- 不需更新 Windows。
- 實機：2026-10-21 使用者確認主 Mac 返程慢／快各十次正常。Dell 上移動距離偏短，離開 Mac 時管理視窗跳出。

## 0.6.1（2026-10-16）

- 輸入停止區分 pause 與 disconnect。系統停用 tap 或前景被接管時只釋放鍵鼠，保留連線與延伸。
- Space 切換與 tap 逾時可在十秒內最多重啟三次。
- `ContinuousScrollDelivery`：觸控板連續捲動以 16 ms 小窗累積、8 ms 計時器發送，最多 64 個片段。零像素不轉成粗行數。
- 探索納入有效的 Bridge link-local 候選。
- 實機：使用者確認左右滑動切換桌面正常，Windows 觸控板捲動平順。Windows→Mac 返程仍卡住。

## 0.6.0（2026-10-15 至 10-16）

- 工作區收斂為「電腦／模式／排列」三區，加入速度快捷選擇、綠色跨越邊界、線材／埠狀態、功能版本檢查與安裝檔另存。
- Windows Agent 把 TLS 與首個 frame 的握手放入最多八個獨立工作；半開連線不再阻塞服務監控。
- 開啟自動連線後，Mac 可在喚醒時尋找原電腦；恢復後仍需使用者自行開始控制。
- 版本判斷依已認證的 Hello 與功能能力，不強制相同版本。
- 實機：2026-10-16 有線 USB4 連線、首次啟用 Mac 延伸即完成首幀與提交。使用者確認 Windows 左緣回 Mac 右緣、Dell↔Windows 正常。探索曾選到 Wi-Fi 位址而握手逾時，已補選路回歸。睡眠／解鎖恢復、暫時斷線、Wi-Fi 備援尚未實機驗收。

## 0.5.8（2026-10-15）

- 排列新增近距離縫隙提示與貼齊入口；修正已接上方螢幕時漏吸附旁邊小縫隙。
- 新增可保存的 Windows 游標速度（0.5–3×，預設 1.5×）與捲動速度（0.1–1.5×，預設 0.5×）。
- Windows 0.5.7 可沿用。
- 實機：Mac 速度調整、重開保存、貼齊與取消介面已觀察。2026-10-16 使用者確認 Windows 左緣直接回 Mac 右緣正常。

## 0.5.7（2026-10-15）

- 返回 Mac 時從跨入邊緣向內保留最多 8 個邏輯點。
- 正常返回且串流 active 時，Windows 游標停在接收視窗內並由接收視窗隱藏。需兩端 0.5.7。
- 連線詳情新增 Windows 移動處理的平均／最長毫秒與樣本數。
- 實機：使用者確認 Windows 移動順暢、點擊正常、閒置游標會消失；仍回報返程跳回。

## 0.5.6（2026-10-15）

- 修正 Mac 原生畫面跨越時略過中間 Windows 的路由。
- 實機：有線雙機，使用者確認主 Mac 與 Dell 兩側皆可跨入 Latitude、操作並返回；Mac 視窗拖至 Dell 正常。見 [2026-10-15 紀錄](docs/hardware-runs/2026-10-15.md)。首幀逾時曾發生一次，重啟共享後恢復，原因未證實。

## 0.5.5（2026-10-15）

- `NativeSurfaceMapping`：原生與邏輯游標邊界的來源判斷、夾入與位移換算。
- 事件 tap 提供計數（移動、到達邊界、來源未辨認等），不含輸入內容。
- 實機：使用者回報兩個 Mac 畫面都無法跨入 Latitude，於 0.5.6 修正。

## 0.5.4（2026-10-14）

- App 封裝改用 release 建置。擷取使用 420v／BT.709；VideoToolbox 啟用低延遲 rate control。
- `EncodedFrameGate` 只允許兩張 pending 影格，超過 150 ms 不傳送。
- LinkPong 可帶影像統計（接收／繪製影格率、解碼／轉換／繪製耗時）。
- 實機：使用者確認持續捲動清楚順暢，鍵鼠正常。捲動穩態 fps 與長時間效能未量測。

## 0.5.3（2026-10-14）

- 平均位元率目標由 12 提高到 48 Mbps；H.264 Baseline 改成 High。維持 1080p30 與每幀獨立 IDR。
- 實機：使用者先確認清晰度改善，之後回報仍模糊並卡頓，於 0.5.4 處理。

## 0.5.2（2026-10-14）

- Mac：新虛擬螢幕註冊檢查改為在最多 40 次、每次 50 ms 內等待 active、非 builtin、非 main 條件同時成立。
- Windows：接收視窗改用離屏畫布合成後單次 BitBlt。
- 實機：真實首幀提交成功。Windows 0.5.2 後使用者確認不再閃爍，拖曳與鍵鼠正常。

## 0.5.1（2026-10-14）

- 兩端新增「複製診斷摘要」，只輸出允許清單內的欄位。
- 延伸畫面依目標螢幕保持比例置中，必要時留黑邊。
- 根目錄 `VERSION` 成為打包版號唯一來源；`build_all.sh` 以鎖目錄阻止並行，並產生 `dist/build-status.json` 與 `dist/verification.json`。
- 實機：使用者確認跨兩台 Windows 螢幕並返回 Mac、記事本打字點擊捲動、微軟注音 Shift／Caps／Fn 切換、Mac 游標接管皆正常。Mac 診斷預覽與複製已驗證。

## 0.5（2026-10-13）

- 不再限定 Latitude／Dell 或兩個 Windows 螢幕。原生路徑使用動態排列，合計最多 8 個 surface，Windows 接受 1–7 個螢幕。
- 接收視窗可選任一活動 Windows 螢幕，內建面板需明確選擇。
- 排列加入磁性拖曳、可自訂螢幕名稱、可縮放捲動的畫布。
- Mac 提供含同版 Windows installer 的 DMG；Windows 安裝精靈區分新裝、更新、解除安裝。
- 實機：Mac 主要介面、吸附、命名、取消、縮放捲動、配對表單與安裝檔入口已觀察。

## 0.4 至 0.4.4（2026-10-13）

- 0.4：六位一次性配對碼。Windows 顯示碼，Mac 輸入，Windows 允許當前要求。公開 PEM 與完整指紋移到進階備援。
- 0.4.1：Mac 在程序內暫存已授權的秘密，減少重複鑰匙圈提示；鎖定與睡眠時清除。
- 0.4.4：Windows 鍵盤注入改用 Set-1 掃描碼。Mac 手勢層把單按 Caps／Fn 映射成可保存的 Windows 輸入法快捷鍵。`RemoteCursorCapture` 補上前景接管、解除游標連動與平衡的隱藏／顯示。
- 實機：有線加密連線、真實螢幕 inventory、排列保存。使用者確認跨兩台 Windows 螢幕、記事本打字、返回 Mac；0.4.4 的微軟注音切換與 Mac 游標接管正常。六位碼的完整流程（錯碼、拒絕、逾時）尚未完整觀察。

## M4（0.3.0-dev，2026-10-13）

- Windows 原生 Win32 管理視窗、通知區圖示、每使用者安裝程式、登入後啟動選項（預設關閉）。
- 獨立 guardian 程序擁有按住集合與 SendInput；父程序退出後仍重試釋放。
- EDID 序號或 device path hash 的 stable_id，用於螢幕重新綁定。
- IP 更新後重建 listener；DNS-SD 探索只提供未驗證提示。
- 連接狀態：兩端介面、IP、RTT、協商速度、螢幕訊號類型；已配對路徑的自動選擇（預設關閉）。
- 實機：Windows 安裝、更新、主視窗啟動已由使用者確認。guardian 的原生 SendInput 與鎖定解鎖重試尚未實機驗收。

## M3（2026-10-13）

- Mac 虛擬顯示器（固定 VirtualDisplayKit revision 的 private declarations）、ScreenCaptureKit、VideoToolbox H.264。
- 控制與影像兩條獨立 mutual TLS 連線；Windows Media Foundation 解碼與 GDI 繪製。
- 交易：prepare → ready/grant → video connect → first-paint → commit/ack。
- 首輪限定外接 1920×1080 橫向螢幕（0.5 放寬）。

## M2（2026-10-12 至 10-13）

- TCP + mutual TLS 1.3 控制／輸入通道；雙端釘選 SHA-256 葉憑證；私鑰由 Keychain／DPAPI 保護。
- 原生 CGEvent tap → 邏輯拓撲 → 有界佇列 → TLS → Windows 輸入護欄 → SendInput。
- 當時由兩端人工交換公開憑證並核對指紋（0.4 起改為配對碼，人工方式保留為進階備援）。
- Mac 主 run loop 每 200 ms 續租；3 秒未續租時 Rust watchdog 撤銷 session。

## M1（2026-10-12）

- 共用 Rust 核心：拓撲、排列、狀態機、設定。協定編碼層與防呆。模擬 CLI。
- OpenCode 建立主要 core／session 程式；後續平台整合與修正由本地代理完成。
- 2026-10-12 使用者補充：螢幕位置不可寫死，必須能像 Windows 多螢幕設定一樣自行調整。
