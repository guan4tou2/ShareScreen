## 0.14.4-dev Windows 本機測試版

- 視窗位置計算涵蓋負座標、工作列、視窗超出可用面積及非接收螢幕。C++ 測試與 Windows 交叉編譯 Clippy 通過，Windows 安裝檔及 Agent 的 PE 匯入核對通過。
- Latitude 安裝後 Agent 的 SHA-256 與本機建置相同。Mac 0.14.3-keys.1 重新連線，App 回報延伸及鍵鼠控制已啟用。
- 使用者以 Windows 本機鍵盤將記事本送到 Dell，確認一般與最大化視窗均能自動回到 Latitude。

## 0.14.3-keys.1 本機測試版

- 219 項 Swift 測試通過，包含舊設定相容、雙 Ctrl 按下及放開順序與右 Option 映射。Mac 安裝版與前一版的指定簽章要求相符。
- 已核對目前配對裝置使用雙 Ctrl 配置，Windows 端維持 0.14.3。USB4 雙通道已建立，App 回報鍵鼠及 1920×1080 外接螢幕延伸已啟用。
- 使用者在 Windows 記事本實測 ⌘ 與 Control 的全選、複製、貼上，以及右 Option 對應 Win、返回 Mac 後的原生快捷鍵，均正常。另發現記事本會開在被延伸桌面蓋住的 Windows 螢幕上。
- 已寫入跨螢幕共用桌面偏好。尚未重新登入，執行中的 AppKit 仍回報獨立 Spaces。

## 0.14.3-dev 雙機驗收，2026-12-17

- Windows 11 的 Agent 與 Actions 同一提交的成品 SHA-256 相符。Mac 使用 Release 內容重新套用既有本機開發簽章，通過舊版 designated requirement，比對內嵌 Windows 安裝程式一致。沿用配對與操作權限，未測原始 ad-hoc 版的權限保留。
- 透過 USB4 直連，Dell 1080p30 H.264、Windows D3D11。延伸首次就緒 3294 ms，沒有自動重試。使用者確認視窗拖曳、捲動、跨入 Latitude 與返回、按鍵操作正常。另回報 Command+C 對應 Win+C，獨立 Spaces 下視窗無法跨桌面顯示。
- 13 次接管、13 次返回。接管至首筆移動入列平均 16.6 ms，最大 46.8 ms。回 Mac 平均 13.2 ms，最大 21.8 ms。這些是 App 內部耗時，未量測端到端顯示延遲。4625 筆事件中 286 筆等待超過 50 ms（6.18%），最長 469.2 ms，仍有長尾。未開啟軌跡錄製。

- 另以 paired_hosts 暫時測試身分跑兩輪。Mac、Windows 各自回環均通過，USB4 動態埠 Mac → Windows 均 TCP 逾時，Windows → Mac 均 TLS 逾時。未調整防火牆。這套獨立測試沒有讀寫系統剪貼簿，正式 App 的複製貼上需另外驗證。

## 0.14.2 開發版，2026-12-16

- Rust 通過 163 項，略過需實機的 paired_hosts 與 guardian 輔助程序。Swift 通過 216 項。另通過 7 項封裝流程測試、模擬流程及 C++ 比例、游標、邊界檢查。
- 新增回歸測試涵蓋接收端準備與首幀期限分離、舊串流影格隔離、首張冷啟動影格、延遲列舉與取消、重試條件、停止後晚到的 ready 和 active、工作區更新次數、游標圖示取樣及等待比例。未執行硬體編解碼與實際系統權限操作。
- build_update 已完成。DMG 掛載內容、開發簽章、Windows 安裝程式與相依檔、兩端 SHA-256 均核對通過。上版安裝檔備份位於 dist/rollback/0.14.1-dev。
- 本次未更新已安裝版本、未操作實機，待依 [0.14.2 驗收流程](HARDWARE_ACCEPTANCE.md#0142-首幀與鍵鼠延遲) 比對冷啟動與慢事件。上一輪實機結果見 [12 月 16 日紀錄](hardware-runs/2026-12-16.md)。

## 0.14.1 開發版，2026-12-16

- build_update 完成。沿用本機開發簽章要求，唯讀掛載 DMG 核對 App 簽章與內附 Windows 安裝檔，兩份 SHA-256 均符合 dist/verification.json。簽章後的 App 首頁啟動時偵測到 641 × 720 可見視窗。
- Rust 161 項通過，預設略過 paired_hosts 和 guardian 測試輔助程序。Swift 206 項通過，封裝流程 7 項通過。C++ 驗證顯示比例、游標合成、邊界移動、拖曳、返回和角色切換的等待、逾時及錯誤取消。
- 另以兩個 Mac 本機程序執行 paired_hosts，使用各自的測試身分與回環位址完成文字往返。測試使用記憶體剪貼簿，未讀寫系統剪貼簿。附件測試涵蓋文字同時傳送、圖片與檔案各自保留及清除待收資料。
- 使用獨立暫存設定啟動 Mac debug 設定、裝置、螢幕和診斷入口，四次均偵測到 760 × 700 的可見視窗。只檢查啟動與視窗大小，未操作按鈕或檔案對話框。
- 0.13.0-dev 與本輪中間版 0.14.0-dev 的 DMG、EXE 已分別在 dist/rollback 內核對 SHA-256。只供手動重裝，未進行降版安裝或使用者資料還原。
- Latitude 本次未接受 SSH 金鑰登入。未更動已安裝版本。Windows 主控跨屏、兩端系統剪貼簿、真實檔案另存與升級保留權限均待 [雙機驗收](HARDWARE_ACCEPTANCE.md)。舊版實測結果不可直接套用。

## 0.13.0 開發版，2026-12-16

- 完整 build_update 流程通過。Rust 157 項通過，paired_hosts 與 guardian process_helper 兩項標記忽略。Swift 205 項通過，另有 6 項建置流程測試、比例與游標合成檢查。4K60 HEVC 的加密測試使用合成封包和記錄接收端，未測試實際解碼。
- 以獨立暫存設定啟動 macOS debug 的螢幕、裝置、設定、診斷四個入口，四次均偵測到 760×700 的視窗。簽章後的開發包亦偵測到視窗。這是啟動檢查，未執行每個按鈕、拖入或取消對話框操作。先前安裝的程式未被替換。
- Mac 沿用本機簽章要求，驗證 DMG 掛載內容、內附 EXE、Windows 匯入依賴與兩份 SHA-256。尚未驗證更新後系統權限保留。
- Windows SSH 未接受批次金鑰登入。未在 Latitude 安裝或執行新版，連線復原、雙向小檔傳送、硬體編解碼與輸入手感仍依 HARDWARE_ACCEPTANCE.md 驗收。

## 0.12.0 開發版，2026-12-16

- Mac 測試 154 Rust、200 Swift、6 項建置流程，另有畫面比例與游標合成檢查。Latitude 的隔離測試程序通過 one_time_host 兩項、reverse_control 一項，均使用記錄後端。
- scripts/test_two_hosts.py 接受已準備好的兩端 paired_hosts 執行檔與 SSH 連線。Mac 與 Windows 各自在同一台機器跑兩個程序時可完成測試文字往返。兩台真機透過 SSH 轉送成功。有線直連時，Mac 主動連線報 handshake-timeout:tcp，Windows 主動連線首次 handshake-timeout:tls，再試成功。使用臨時連接埠與測試身分，未驗證正式 App 共享埠。
- Mac 介面驗證已從主控切入接收、選擇有線 IPv4、返回主控。Windows 前景控制視窗、兩台同平台電腦的真實鍵鼠與權限保留尚待驗收。測試未安裝更新或更改防火牆。

## 0.6.6 恢復 Mac 原生游標候選，2026-10-30

0.6.5 的方向鍵已實機通過，但 Mac↔Dell 與跨 Windows 返回未通過。移除 0.6.3 引入的 Mac 延伸相對加速／逐事件定位，以及 0.6.4 依假定定位回饋扣除 relative delta 的路徑；沒有本機事件量測支持該扣除，不能將舊合成測試當成根因證明。Mac 內部依 macOS 實際游標位置，只有共同邊界做邏輯路由；成功定位後的單調時間界線延伸至所有 Mac 螢幕交接，普通移動不再重播，原生拖曳保留修正後位置。

38 項定向 Swift 測試通過，涵蓋目前保存排列、虛擬螢幕原點變化、不同 relative delta 不放大原生位置、交接前舊事件、拖曳與兩條 Windows 返回。獨立 Mac 延伸倍率暫停，介面保留 Windows 游標／捲動，舊 extension_pointer_gain 欄位保存但不生效；Dell 游標速度需求仍未完成。Windows 0.6.5 可沿用，不需更新或重新配對。正常 build_all 完整通過 128 Rust／138 Swift／5封裝流程、fmt／clippy、C++ geometry／buffer、Windows imports、release App／strict ad-hoc簽章、唯讀DMG／ZIP／payload／指南副本核對，收據與 SHA256SUMS 為0.6.6-dev。Windows三項既有警告保留。CUA最終介面確認0.6.6與兩個Windows速度滑桿，保存設定／排列保留；TLS已連Windows0.6.5並通過相容檢查，RTT樣本2.3ms。新版實際兩項權限待認可，已準備系統項目，控制未啟用。雙機跳回／卡邊尚未重新驗收。

## 0.6.5 方向鍵候選與建置恢復，2026-10-30

Mac方向鍵VK對應正確；Windows掃描碼缺E0時原來漏設extended，新增依VK身分補齊及十種方向／導覽鍵keydown／keyup、四種真正數字鍵盤反例。隔離舊編碼在新增案例失敗，新Windows六項編碼測試通過；Mac新增方向鍵／數字鍵盤區分。尚未量測原Windows worker的MapVirtualKeyW輸出與版號，不能宣稱唯一實機根因已證實。

正常完整build_all通過128 Rust／144 Swift／5封裝流程、fmt／clippy、C++geometry／buffer、Windows imports、release App／strict ad-hoc簽章、唯讀DMG／ZIP／指南與副本一致性，收據及SHA256SUMS 0.6.5-dev。保留原Windows三項clang警告。暫存LLVM-MinGW恢復官方同版並核對SHA。release巨集E0463經最小載入探針定位為macOS27/Rust資訊剝除造成LINKEDIT未對齊；Cargo build-override strip=none後正常建置，未變更App效能設定或全域工具版本。

最終App CUA確認版號0.6.5、保存設定正常，使用者認可後實際兩項權限就緒。臨時installer-only入口有線位址169.254.129.245:8765，回環Handler完整下載與收據SHA一致、其他路徑404；有線服務後續出現實際accept後，Mac有線URL完整GET與收據SHA也已核對成功，未改系統網路／防火牆；其後觀察Windows完整GET，使用者確認更新並啟動，臨時入口已關閉。初次App連線No route65，但單次有線TCP可達、區網開關已on；正常重開同一App後TLS成功，連線詳情實際核對Windows0.6.5、RTT樣本1.7ms，未改網路或權限。使用者已實測確認方向鍵與Shift選取正常、不再輸出數字，Windows原症狀通過。其後Mac延伸一次即active／控制啟用，已交由使用者測Mac↔Dell跳位、拖曳與兩條Windows往返，使用者後續確認Mac↔Dell仍跳回／卡住，跨Windows及返回也有問題，候選未通過。剪貼簿跨OS未實作，已明確回答使用者，未將功能詢問當成新增授權。詳見 docs/hardware-runs/2026-10-30.md。

## 0.6.4 Mac → Dell 跳位候選，2026-10-21

使用者確認 0.6.3 管理視窗正常，但 Mac 往 Dell 會跳回 Mac 右側，拖曳／往返未通過。當時仍有加密連線、Mac 延伸與控制 active；Windows 接管／返回各六次、來源未辨認及擷取復原皆零。這些彙總不能替代跳位瞬間證據。已改用目前「Windows 在 Mac 左、Dell 在兩者上方」的保存幾何重現，不以舊配置代驗收。

CursorWarpCompensation 扣除成功定位可能混入下一筆 relative delta 的位移，在倍率前處理並同步修改給 Mac App 的拖曳 delta；按單調時間先後消耗，多次定位只扣一次。先補償再丟棄交接舊位置，stop／start 清空；最多128筆記憶體、過量停止，診斷僅補償次數。原前景視窗與速度／配對／排列不變。上游 SDL 的 Cocoa 處理支持此缺口假設；未直接量測本機 CGEvent，不能宣稱實機根因已證實。

六項新增測試包含當前幾何中大定位被再放大的反例、補償後留在 Dell、Cocoa 拖曳事件欄位、排隊／多定位／被丟棄事件／未知 timestamp／容量與清除。中間35項定向通過；最終 build_all 全通過127 Rust／143 Swift／5封裝流程、fmt／clippy、C++檢查、Windows imports、release App／strict ad-hoc簽章、唯讀DMG／ZIP／指南副本一致性，收據及 SHA256SUMS 0.6.4-dev。開啟最終 App 時 CUA 明確回報 Mac locked，已請使用者自行解鎖；新版 UI／實際權限尚未觀察，跳位／拖曳與原已通過視窗行為仍待實機。詳見 docs/hardware-runs/2026-10-21.md。

## 0.6.3 管理視窗與 Mac 延伸速度候選，2026-10-21

0.6.2 主 Mac 返程十次已通過；本輪使用者回報跨出 Mac 會跳管理視窗、Dell 游標距離變短。候選在前景 activate 前暫時隱藏一般可見管理視窗，返回放回背景且只在仍持有前景時還原先前 App；保留 hide／associate 平衡與失敗回滾。虛擬 Mac surface 使用獨立相對移動倍率，0.5–3×、預設 1.5×，分開保存且不改實體 Mac 路徑；延續原返程時間戳過濾及拖曳保護。

最終 build_all 全通過：127 Rust／137 Swift／5 封裝流程，fmt／clippy、C++ geometry／buffer、Windows imports、release App／strict ad-hoc codesign、唯讀 DMG／ZIP／payload／指南副本一致性；收據／SHA256SUMS 為 0.6.3-dev。預檢曾因暫存工具鏈不存在中斷，官方同版本 SHA 核對恢復後完整重跑；非產品測試失敗。三項既有 Windows manager 警告保留。

CUA 最終 App 版號 0.6.3，三個速度滑桿可讀；單獨把延伸 1.5→1.6、其他速度不變，退出重開後保留，再還原 1.5。使用者重新認可後，CUA 實際權限均就緒、原 Windows 加密連線與排列恢復；第一次延伸首幀逾時，產品入口重試一次成功 active／鍵鼠啟用，未更新 Windows。首幀逾時根因仍未確定。已交由使用者測視窗不跳出、Dell 手感／拖曳與返程，尚待結果，未以單元測試替代。詳見 docs/hardware-runs/2026-10-21.md。

## 0.6.2 主 Mac 返程十次實機通過，2026-10-21

沿用 10/16 完成的 0.6.2 成品，沒有改碼／重建簽章／重跑無變更測試。CUA 實際兩項 Mac 權限已就緒、原配對加密有線端點連通，RTT 當下 1.2 ms。初始鍵鼠因 Mac 前景接管暫停，連線仍在；既有彙總有六次 Windows 接管、五次返回 Mac、五筆舊移動過濾，來源未辨認與擷取復原都是零。這些是累積診斷，不能取代使用者的卡邊觀察，也不是本輪新測結果。

本輪重新啟用 Mac 延伸一次完成 preparing → active／首幀與鍵鼠控制，原排列仍就緒。使用者確認主 Mac 返程十次均正常；Dell 組僅回報游標距離變短，未推定其他子項通過。另回報移出 Mac 時管理視窗跳出，兩項正在修正。Windows 發行版號仍無法從 Hello 辨識，沒有強迫更新或重配對。詳見 docs/hardware-runs/2026-10-21.md。

## 0.6.2 返程交接與 Mac 負載候選，2026-10-16

0.6.1 實機桌面切換與捲動通過，Windows → Mac 仍卡住；原連線／延伸／控制維持 active，來源未辨認與擷取復原都是 0。關閉管理視窗仍卡，不能把 SwiftUI layout 單獨當成根因。真實三螢幕幾何的 864 左邊／1,031 上邊共同點逐一通過。效能調查找到重複狀態每 200 ms 發布及逐事件 CG inventory 查詢，對本機 500 次查詢樣本平均 0.561 ms、最長 79.776 ms；45 秒原程序有大量主緒 UI layout，但沒有輸入時間對齊，不以採樣當成卡邊瞬間的直接證明。

候選移除同值版本／權限發布、以系統配置通知 revision 快取穩定螢幕資料，保留定期重驗及觀察失敗時逐事件檢查。返程 warp 後用單調時間界線略過在游標 detached 期間排隊的舊移動，沒有固定等待時間。CGEvent 新空事件 timestamp 實測為 0，已在封裝前改為 DispatchTime 並補真實時鐘回歸。診斷新增 Mac 處理耗時、返回／舊移動過濾次數，只存彙總。

已見相同狀態 20 次發布回歸在原碼失敗，修正後通過；31 項中間定向、123 項中間完整、127 項加 handoff、5 項最終時鐘／handoff 測試分別通過。最終 build_all 全部通過：127 Rust／128 Swift／5 封裝流程、fmt／clippy、C++ geometry／buffer、Windows imports、release App／strict ad-hoc 簽章、唯讀 DMG／ZIP／payload／指南副本核對；verification 與 SHA256SUMS 為 0.6.2-dev。三項既有 Windows manager 警告保留。先前自動審查用量問題已恢復，沒有繞過審查。

使用者選擇本輪先完成 Mac、雙機稍後測。CUA 已實際開啟最終 App，設定頁顯示 0.6.2、保存的 Windows 名稱／位址、微軟注音 Shift、游標 1.5×／捲動 0.5×；工作區保存三螢幕與三條共同邊界離線預覽。未接線刷新顯示三個空 Thunderbolt／USB4 埠、23:16 觀察時間，不再沿用下午接線結果；離線診斷不顯示連線成功或舊效能樣本。診斷摘要展開的 CUA 操作未使三角狀態改變，未宣稱其展開操作已通過；沒有據此改產品。已關閉診斷並回到工作區。新版實際 AX／capture 仍待認可，按使用者安排留到雙機前；本輪未要求重配對、未操作 Windows。真實返程與原已通過行為回歸仍待雙機，不宣稱卡邊已修復。

## 0.6.1 輸入連續性候選，2026-10-16

0.6.0 真實有線雙機短測中，使用者確認直接 Windows ↔ Mac 與 Dell ↔ Windows 均正常且不跳回；後續仍回報切換 Mac 桌面／全螢幕會斷線、偶發卡邊、捲動慢快慢。CUA 留存舊輸入擷取停用／安全輸入共用錯誤，並確認舊 onStop 會排入全 session disconnect；不能以該共用字串推定實際安全輸入。0.6.1 區分輸入暫停與安全／緊急停止，Space／timeout 有界復原，生命週期 token 阻擋過期 teardown；返程完成 warp 後不重播同一筆移動。連續捲動零像素不再轉成行數突增，以 16 ms 小窗／8 ms 排程分散，切換擁有者清除，其他輸入前提交或取消多餘待送量，離散滾輪維持原路徑。已認證前提下，探索優先納入有效 Bridge IPv4 link-local 候選，手動連線成功會清除過期停止提示。

34 項定向 Swift 通過。最終完整 build_all 通過 127 Rust／115 Swift／5 封裝流程測試、fmt／clippy、C++ geometry／buffer、Windows imports、release App／strict ad-hoc codesign、唯讀 DMG／ZIP／payload／指南副本一致性，收據 0.6.1-dev。最後 Space 判斷與排序邊界微調後另跑最終 Swift 全部 115 項通過，release 成品含最終原始碼；Windows manager 三項既有 clang 警告未修改。

CUA 已開啟最終 dist/ShareScreen.app，工作區與三個螢幕離線預覽可用；游標 1.5×／捲動 0.5×保留。實際 AX／capture 檢查皆待授權，系統設定舊開關雖為 on 仍不代表新版可用，已選好 ShareScreen 並請使用者重新認可。Windows 不需為本輪 Mac 修正更新。其後使用者重建兩項權限，CUA 實際皆就緒；保存有線端點 mutual TLS 成功，原排列核對完成，繼續 Mac 延伸一次完成首幀／active 與鍵鼠控制。實際 Bridge → USB4 P2P 路徑、RTT 1.7 ms 樣本已確認，非最大吞吐證明。使用者其後確認 Space／全螢幕切換正常、觸控板捲動／停止／切視窗平順；仍有 Windows → Mac 返程卡邊，關閉管理視窗對照也未改善，返程未通過。

# 驗證紀錄

## 0.6.0 工作區、恢復與連接偵測候選，2026-10-15

使用者授權前一輪六項流程／介面改善並加入線材／埠偵測。新增三區工作區、快捷／細調共用速度、保存 Windows 名稱與偏好模式、真實共享邊界綠線與箭頭、錯誤引導、固定安裝位置／權限檢查及 Windows 安裝檔另存。未改寫私人金鑰、TCC 或配對，不啟動公開下載入口。正式固定簽章仍缺合法 identity，新增正式封裝要求旗標，缺 identity 在預檢失敗，不把 ad-hoc 包標為正式版。

AppState 喚醒恢復受既有自動連線偏好控制，手動中斷取消，暫時失敗有限重試，身分／協定／環境／backend 錯誤停止自動恢復；只核對未變更的已套用幾何，不自動啟用控制或串流。Agent 原本在 listener 主迴圈 await 一個 TLS／首訊息握手，阻塞其他 accept 及 supervisor；改為最多八個 pending task，認證後唯一 slot 不跨網路 await 持鎖。隔離真 TLS 測試中，一個停在 TCP 的連線不妨礙正常 mutual TLS、版本取得、監控 tick 或一秒內 shutdown；不能據此宣稱過去所有實機 timeout 的唯一原因已證實。

macOS 系統觀察：SCNetworkInterface 顯示 bridge0 為 Bridge，採橋接標籤而不以 Thunderbolt 名稱當協定。system_profiler 當下回報三個空的 Thunderbolt／USB4 埠；不把 Up to 40 Gb/s 顯示為線材協商速率。HardwareReader 在背景限十秒／1 MiB／64 顯示項目，輸出只保留名稱／埠號／狀態／速率，原始暫存清除，不進入複製診斷摘要。Windows 螢幕連接類型沿用原有資料；尚無所有 Windows USB 插孔或機身位置的通用辨識。

最終 build_all 已通過：127 Rust、102 Swift、5 封裝流程、fmt／clippy、C++ geometry／buffer、Windows imports、release App／strict codesign／唯讀 DMG／ZIP／payload／指南／副本核對；收據與 SHA256SUMS 為 0.6.0-dev。Windows manager 三項既有 clang 警告保留。

Mac CUA 實際驗證：641×720 points 主畫面三區與捲動；模式說明可收合，快捷「快」變為 2.2／0.8、恢復標準 1.5／0.5 並同步設定；Windows 名稱輸入即保存，測試後還原空值；排列顯示三條共同邊界及可讀雙向箭頭，沒有修改既有排列。安裝檔另存取消與實際匯出到隔離 tmp 資料夾通過，副本與當時 installer 收據 SHA256 完全一致，測試副本已清除。硬體刷新實際顯示三個空 Thunderbolt／USB4 埠與最後觀察時間，不顯示未連接的最高能力為協商速率。最終介面工具有兩次 ScreenCaptureKit -3811，重試原生 AX 正常；不是 ShareScreen 首幀／串流錯誤，不以此改產品。最後版本主畫面已重新開啟。

實際 code-signing 身分唯讀計數為 0，成品仍 ad-hoc／未公證，最終 AX／capture preflight 待認可；未要求目前不在 Windows 身邊的使用者立刻重授權。正式固定簽章仍缺憑證；Windows 0.6.0 原生更新與睡眠／插拔恢復、實際兩端路徑及原返程／速度待雙機驗收，不宣稱已實機通過。

Windows 目前不在使用者身邊，雙機喚醒／插拔／速度／原本跳回問題待實測，不以測試或安裝包取代。

## 0.5.8 小縫隙與操作速度候選，2026-10-15

實際新排列中 Mac 右緣 2927、Latitude 左緣 2939，相隔 12 個邏輯點；兩者仍透過上方 Dell 連通，所以整體驗證通過卻不能直接側邊跨越。精確幾何回歸先重現舊吸附保留 2939，修正後貼至 2927、核心雙向路由通過，並保留上方接觸、避免重疊及不誤吸遠距離。11 項 arrangement_boundaries 通過。Swift 新增小縫隙提示／一鍵貼齊／取消與套用保存，以及獨立游標／捲動速度、細微位移累積與舊設定相容，91 項 Swift 通過。完整 build_all 通過：126 Rust、91 Swift、4 封裝流程、C++ geometry／buffer、fmt／clippy、Windows imports、release App／strict codesign／唯讀 DMG／ZIP／payload／指南／副本核對，收據 0.5.8-dev。CUA 實際調整游標 1.6×／捲動 0.4×，保存及重開後兩者仍保留；恢復建議值後實際保存 1.5×／0.5×。排列的 12 點提示、貼齊消除提示及取消還原皆操作通過；最終套用前 Mac 鎖定，保存仍 x2939，未宣稱已套用。新簽章實際 AX／capture 待授權，已請使用者解鎖並重新認可。使用者完成新版授權後實際 AX／capture 允許、曾成功連線；後續 Mac 睡眠停止，重連握手逾時，待 Windows 重啟共享。期間原生「貼齊此邊」→「套用」顯示保存成功，唯讀 config 確認 Windows x2927、Mac／Dell 不動，速度 1.5／0.5。雙機直接返程與偶發跳回仍待驗收；Windows 0.5.7 可沿用。

## 0.5.7 返回游標與移動卡頓候選，2026-10-15

0.5.6 兩側短測後，使用者回報 Mac 延伸模式 Windows 移動一頓一頓、返回殘留與偶爾跳回 Windows。加入返程邊界內縮、虛擬原點重讀、正常返回在 active 接收視窗內停放閒置 Windows 游標、prepared typed 路由與有界移動耗時量測。局部路由基準並非 Windows 卡頓根因證明；完整 build_all 通過：124 Rust、83 Swift、4 封裝流程、C++ geometry／buffer、fmt／clippy、Windows imports、release App／strict codesign／唯讀 DMG／ZIP／payload／指南／副本核對；收據為 0.5.7-dev。使用者已確認兩端更新 0.5.7／Windows sharing，CUA 實際 Mac AX／capture 通過；使用者完成鑰匙圈提示後連線成功、保存排列套用；首次延伸 first-frame-timeout，重試後首幀與控制 active（未再重啟 Windows）。使用者其後確認 Windows 移動順暢、點擊正常、閒置游標正常消失；仍會跳回 Windows，返程驗收未通過。詳見當日 hardware-runs 最新節。

## 0.5.6 Mac 延伸兩側跨入 Windows 實機通過，2026-10-15

0.5.5 實機未通過，兩個 Mac 畫面皆無法跨 Latitude。真實原生兩 Mac 畫面相鄰，保存邏輯排列卻有中間 Windows；原處理在 native transition 時直接重設來源。0.5.6 候選先沿上一來源跨邏輯邊界，修正不共用邊界的原生跳轉，並更新虛擬原生位置。定向 9 項 Swift 測試含 helper→Rust C ABI 兩側進 Windows、下方保持來源及初始來源通過。完整 build_all 通過：120 Rust、78 Swift、4 隔離封裝流程、C++ 畫布／比例、fmt／clippy、Windows imports、release App／strict codesign／DMG／ZIP／payload／指南／副本一致性，收據 0.5.6-dev。使用者已重建權限，CUA 實際 AX／capture 允許，TLS／inventory／排列套用通過；啟用延伸兩次遭 first-frame-timeout，Windows 重啟共享後正常重連、首幀提交與控制 active。使用者分別確認主 Mac→Latitude 可進入、點擊打字並返回；Mac 視窗拖至 Dell、放開後 Dell→Latitude 可跨入、操作及返回，最後回 Mac 正常。本次兩側跨機路由及 Mac 視窗拖曳實機通過，Windows 實際沿用 0.5.4。首幀逾時仍僅確認重啟共享後恢復，未證實其根因；不將本次路由通過延伸為 Wi-Fi、其他螢幕排列或長時間穩定性驗收。

## 0.5.5 Mac 延伸跨入 Latitude 候選未通過，2026-10-15

- 有線恢復、Windows 重啟共享後，在 0.5.4 真實加密連線、兩台 Windows inventory、Mac 延伸／控制 active 中，使用者重測主螢幕及 Dell 的共同上方邊界仍過不去。其後 CUA 控制仍 active，無停止錯誤，不能只以睡眠、有線或 screen height 說明。
- 候選修正原生來源矩形的外側／一點 fringe、來源內邏輯座標夾入、混合 DPI delta，普通移動不被 held-left 誤當 Mac 視窗拖曳。保留共用邊界、空隙拒絕、游標／前景租約、安全停止；加入純次數診斷，沒有座標、键碼或輸入內容。沒有紀錄原生游標座標，不宣稱邊界情形就是唯一根因。
- 新增六項 Swift 行為測試（closed／fractional edge、gap／非有限拒絕、clamping、mixed DPI、普通移動／拖曳、相接來源優先）與前一日同實際幾何 Core 路由測試。120 Rust／75 Swift、4 封裝流程、C++ geometry／buffer、fmt／clippy、Windows imports、release App／strict codesign／DMG／ZIP／payload／指南／副本通過；首次因舊 installer test fixture 名稱碰撞中斷，補原子序號後完整重跑成功，未修改實際 installer 行為。manager.cpp 三項既有警告保留。
- Mac 0.5.5 開啟、實際兩項 preflight 尚未允許，請使用者重建並重開；Windows 0.5.4 沿用。不將系統開關 on、單元測試或封裝當原生路由修复，後續實機確認兩個 Mac 畫面都仍無法跨 Latitude，此候選未通過；0.5.6 的修正與驗收見上節。當時收據為 0.5.5-dev，目前 dist/verification.json 已更新為 0.5.6-dev。


前一日待驗收紀錄（已於上節 0.5.6 實機驗證）：Mac 雙螢幕模式跨入 Latitude。使用者回報停在邊界；當下控制已因睡眠停止、有線 inactive／無 IP，使用者暫無法接線。依保存幾何新增 native_input_route 測試，5 項通過，尚未確認 native event 路由是否有缺陷，未宣稱已修復。詳見本次 hardware-runs/2026-10-14.md 最後一節。

## 0.5.4 低延遲與雙端量測，2026-10-14

- 0.5.3 在短測後又被使用者回報模糊／卡頓，只有 Dell 的 Mac 串流卡、原生 Windows 正常，因此重新開啟問題。沒有把前次「改善」延伸為長時間穩定。
- 修正候選：Mac release 最佳化封裝、直接 420v／BT.709 擷取、硬體低延遲 rate control、最多兩張 pending、超過 150 ms 回覆不送；保留 1080p30／High／48 Mbps 目標、独立 IDR、加密与輸入安全護欄。安全狀態仍每 200 ms 檢查，診斷發布減為每秒。
- 新增 Mac 擷取／送出／編碼／捨棄與 Windows 收到／顯示／解碼／色彩轉換／顯示／畫布尺寸。數值有界且無私人畫面／鍵碼，三秒過期、active stream 與 pending probe 綁定，舊 LinkPong 仍可解析。69 Swift 包含四項 gate backpressure／遲到 callback／過期／freshness 測試；新增 protocol 合理數字／舊欄位及 diagnostics probe／expiry 測試。
- 完整 build_all 成功：119 Rust／69 Swift／4 封裝流程、C++ geometry／canvas、fmt／clippy、Windows native compile／imports、ZIP／installer payload／current guides、App strict codesign／DMG 副本／VERSION 一致性通過。原生 manager.cpp 三項既存警告保留。最初 loopback 遭 sandbox 禁止，正常环境的新診斷測試通過；既有 cache fixture 偶發目錄消失，補原子命名序號，未修改產品金鑰儲存。真 TLS video_transport 的 active receiver 統計傳送四項再測通過；這些 recorder 統計不能代替實際 decoder 的量測。
- 雙端 0.5.4 由使用者完成 Windows 更新、Mac 重新授權；CUA 確認實際 preflight、加密連線、真實 inventory／排列、首幀提交與數字回傳，畫布為 1920×1080。使用者在要求持續捲動約 30 秒後回覆「持續捲動清楚順暢，鍵鼠正常」。本輪操作效果通過；尚未取得捲動穩態 fps，啟動點樣本不能當瓶頸／吞吐證據，根因影響比例未完全證實。Wi-Fi、長時間效能、更多螢幕及故障復原仍需各自驗收。


## 0.5.3 短測改善，後續仍有卡頓／模糊，2026-10-14

- Windows 0.5.2 實機：使用者確認不再閃爍、拖曳與鍵鼠都正常，後續澄清模糊主要發生在移動／捲動時。因此延伸功能可用，清晰度仍待修正版驗收。
- Mac 0.5.3 改用 H.264 High、平均位元率目標 48 Mbps，保留固定 1080p30 與獨立影格，尺寸不一致停止。Windows 0.5.2 支援此 profile，可沿用配對測試；新封裝 Windows 0.5.3 收錄相同閃爍修正。
- 非私人合成文字的本機硬體編碼比較：靜止 PSNR 23.84→32.56 dB；捲動按 frame index 對齊後 23.87→32.54 dB，30 張皆獨立 I 影格。這是 ffmpeg VideoToolbox surrogate，不代替實際 App capture／Windows MF decoder 或 Dell 目視。平均目標不是流量硬上限，彩字 4:2:0、1080p 與 30 fps 限制仍存在。詳細指標見 hardware-runs/2026-10-14-quality-probe.json。
- 完整 build_all 通過：116 Rust／65 Swift／4 項封裝流程測試，C++ 比例／畫布上限、fmt／clippy、Windows imports、ZIP／embedded payload／最新指南、strict codesign／唯讀 DMG 副本與版本一致性通過，dist/verification.json 為本次完整收據。manager.cpp 的 3 個既存警告保留。
- 使用者重新加入並重開後，實際 AX／capture preflight 允許，Mac 0.5.3 與已安裝 Windows 0.5.2 真實加密連線／首幀提交通過，排列重新載入並保存。使用者確認「清晰度改善，沒有閃爍，鍵鼠正常」，短測有改善；後續再次回報模糊與卡頓，因此畫質與流暢度仍未完成驗收。未代 grant 或改動系統保護。Windows 新封裝 0.5.3 未額外安裝，Wi-Fi、高解析度原生影像、長時間負載與故障復原未驗收。

## 0.5.2 Mac 延伸註冊檢查候選，2026-10-14

- 本輪雙機先完成 Windows 0.5.1 更新與 Mac 原生授權，使用者確認 0.5.1 的跨 Latitude／Dell／回 Mac、記事本輸入與點擊捲動、Shift／Caps／Fn 微軟注音、Fn 不中斷及 Mac 游標接管皆正常。此為實體效果使用者回報，Mac CUA 只觀察控制建立，未觀看 Windows。
- 畫面擷取由使用者授權並重開後，原生延伸在 create 的識別檢查拒絕，未提交 Mac 模式。相同 bridge 的 Objective-C／Swift 獨立程式能建立新 ID／活動外接狀態，探測不擷取；App 仍拒絕。註冊 metadata 時序目前是待確認假設，不宣稱根因已證實。
- 候選改為建立前保存 online IDs 與 primary；新 ID 必須非零且不在原集合，start 最多 40 次／50 ms 間隔等待活動清單、active、非 builtin、非 main；過期 epoch 取消。primary 異動不安置，建立 filter 前再核對非原有、非主畫面、非鏡像與 lifetime；未放寬實體畫面擷取保護。加入狀態錯誤文字供實機再定位。
- 完整 build_all 通過：116 Rust passed／0 failed／1 helper ignored（由主測試實際執行）、65 Swift passed／0 failed、4 項隔離封裝流程測試與同源 C++ 幾何通過；workspace fmt／all-target clippy、Windows 交叉建置／26 與 19 imports、strict codesign／DMG／ZIP／payload／版號／說明／副本一致性通過。Windows native manager 有既存的 3 項 clang 警告（字串指標加法及未使用欄位），未在本次 Mac 修正重寫該 UI；不宣稱本輪 Windows native 無警告。CI 未執行。
- Mac 0.5.2 已開啟；新 ad-hoc 簽章使原 AX／capture 紀錄不再通過，已選取 OS 的 ShareScreen 項目並交由使用者自行重建兩項權限。候選原生延伸仍待重試，不能以測試或封裝當成問題已修復。Windows 0.5.1 可沿用，不需要為此 Mac 修正再次更新。

- ShareScreen-Mac.dmg：9,338,969 bytes，SHA-256 `bc61ad803ff5ac87ced77261ce44402b034886f321c722262026328c5088f6f9`。
- ShareScreenSetup-Windows-x64.exe：5,914,624 bytes，SHA-256 `174eb7363c15574412ef6e254f2afd456f809f065594adafab3fb7776219194d`。
- ShareScreenAgent-Windows-x64.zip：2,321,562 bytes，SHA-256 `b6ccb9a6f2076a3eef30766afc977c8de31f2d626c10edb91644a902d99014ad`。

## 0.5.1 畫面比例、診斷摘要與一鍵封裝，2026-10-13

- 使用者明確授權「都做」三項新增改善。Windows 接收器維持固定 1920×1080／30fps 來源，WM_PAINT 先清黑底，再依真正 client 大小保持比例置中，必要時留黑邊；未改既有 native input routing、IME 或 cursor lease。相同原生 header 的 C++ 幾何測試涵蓋 16:9、16:10、超寬、直立、169 組尺寸組合、極小／奇數／4K／上限與非法尺寸，全部通過。這不代表原生解碼、影像內游標與實際跨入／返回已驗收。
- Mac 設定／連線詳情與 Windows 連線詳情加入「複製診斷摘要」。純 allowlist 不輸出金鑰、配對碼、憑證、指紋、裝置名稱、設定路徑、原始錯誤或輸入內容；保留數字 IP、版號與目前狀態，過期／斷線遠端資料不宣稱目前可用。Mac 原生螢幕直接取目前 inventory，避免遠端清單消失時把保存的 Windows 排列列為 Mac 螢幕；回歸測試通過。複製只寫本機剪貼簿。
- 根目錄 VERSION 統一為 0.5.1，產出 0.5.1-dev。build_all 依序環境檢查、隔離封裝流程測試、既有 verify、同源 C++ 幾何、Windows Agent／installer、Mac App／DMG、成品核對；並行鎖、原子階段狀態、失敗清除舊 receipt 與保留退出碼。4 項隔離流程測試全部通過；實際第一次 Windows 原生建置因 crate 內引用寫成 external crate 失敗，確實記錄 failed／Windows 安裝包，修正後最終整份 build_all 成功。未修改權限或啟動控制。
- 最終完整本機流程：116 Rust passed／0 failed／1 subprocess helper ignored（由主測試執行）、61 Swift passed／0 failed；workspace fmt／all-target clippy、Windows gnullvm all-target clippy、模擬切換／斷線復原全部通過。Windows 原生 Agent／installer 交叉編譯及 26／19 imports 通過；未在 Windows 執行此版。CI 已補上流程／幾何檢查與 VERSION.txt 包裝，尚未推送或執行。
- 最終 Mac App strict codesign、DMG checksum、ZIP 與 installer 嵌入 payload、Windows 同版 VERSION.txt、最新隨附說明、App 與 DMG installer／整份 App 副本的一致性檢查全部通過，最後卸載唯讀映像。dist/build-status.json 為 complete，verification.json 版號為 0.5.1-dev；仍是 Mac ad-hoc／未公證及 Windows 未正式簽章的開發包。
- Mac 鎖定時保留 GUI 驗證，使用者解鎖後 CUA 退出舊 App、開啟最後成品。原信任保留、未連線與真實待授權狀態正確；工作區新比例說明與模式 gating 正確。設定顯示 0.5.1，診斷按鈕顯示成功，展開預覽包含 0.5.1-dev／目前 OS／單一實際 Mac 尺寸／未知遠端，沒有憑證或完整指紋。經 Finder 開啟專用空白 temp 文件，再在 TextEdit 按貼上，實際確認完整剪貼簿摘要；專用文件已清空並關閉，沒有對外傳送。直接啟動無視窗 TextEdit 曾逾時，改用專用文件完成驗證；連線詳情第二入口也實際複製成功。
- Mac 視窗維持約 641×720 points，分頁與診斷預覽可用；嘗試縮短高度未造成尺寸變更，不宣稱 540 points 最小高度通過。未更改配對、排列、Keychain 或 TCC；新 ad-hoc 版本的鍵鼠／畫面權限目前真實顯示待授權。Windows 新 UI／安裝／剪貼簿、真影像與非 16:9 跨螢幕、插拔／Wi-Fi 備援仍需實機驗收，不能以建置與幾何測試代替。

成品雜湊（本次最終 receipt）：

- ShareScreen-Mac.dmg：9,323,961 bytes，SHA-256 `207ac026b484029298be8f3a17c64a6cb37fdb01981598be8dfde183dec87a4d`。
- ShareScreenSetup-Windows-x64.exe：5,906,432 bytes，SHA-256 `322560db520127afd3be836c36780b4cf1df5ab6bbed554722fba439a49afea1`。
- ShareScreenAgent-Windows-x64.zip：2,319,183 bytes，SHA-256 `2ae12a947da9475cf7c7d07cb8b15cbc0e8a535c5259a1a7c8f9aa25486d12e9`。

## 0.5 安裝、排列與通用螢幕，2026-10-13

- 使用者授權改善安裝與操作介面，原本的 Mac 延伸驗收接在此改版之後。Mac 改為工作區／設定分頁、依真實狀態的下一步、權限 preflight 及目前程式位置複製入口；原配對與設定格式保留，沒有自動 grant 或自動接管鍵鼠。
- 最終 57 Swift tests passed／0 failed，涵蓋首次使用、重連／錯誤、排列／權限閘門、磁性預覽與放開、名稱持久化／取消、穩定 binding、不同數量與解析度、單一 Windows 面板與多個 Mac 螢幕。初次失敗的 inventory 排序與唯一外接自選已修正；測試 fixture 明確提供串流能力，不把未知能力當可用。Windows host lib 16 passed／0 failed／1 helper ignored，既有安裝回復與 guardian 測試通過。
- 本次 OpenCode 工作逾時且最終 finish error；沒有產出修改，主代理直接完成 Windows manager／setup。新工作區分頁、真實 paired／sharing／stopping 狀態、啟停按鈕 gating；背景安裝 callback 完成後才更新 UI，忙碌時不允許正常關閉。`--uninstall` 不提供安裝操作；成功安裝可啟動精確已安裝 EXE 路徑，移除需明確確認，仍保留配對／額外檔案。
- 螢幕不再限定 Latitude／Dell、三個固定角色或兩個 Windows 螢幕：讀取所有活動 Mac 與 Windows 顯示器，合計最多 8 個、Windows 最多 7 個。接收目標可明確選擇內建或其他解析度面板；固定 1080p30 影像縮放填滿目標，比例不同可能拉伸，不宣稱原生 4K。熱插拔與尺寸變更使舊排列失效，原生控制停止並恢復本機游標。
- Core 43 tests passed，包含磁性吸附、避免第三塊重疊、連通、負座標、距離換算、溢位與 8 螢幕路由。session 影像 transport 4 tests passed（真 TLS、模擬 receiver），影像單元測試 3 passed；原本拒絕內建面板的舊測試改成拒絕非法尺寸／溢位，並新增單面板、角色未知及多個不同尺寸目標的正向測試。全 workspace all-target clippy 與 fmt 通過；並非宣稱完整實機 verify 全部通過。
- 原生首次編譯因 Windows 10 DPI API 未在預設 SDK macro 下宣告、LONG/int 不一致失敗；加入明確 Windows 10 API 版本與正確型別後通過。最終 Windows Agent／installer 建置及 26／19 個 imports 檢查通過。Mac 0.5.0-dev 打包、strict codesign、DMG checksum 驗證通過；同版 Windows installer 已放進 App 與 DMG，App 內副本與 dist 位元組一致、portable ZIP 完整性通過。之前因用量限制發生的自動批准審查失敗已在重置後正常重試成功，沒有繞過保護。
- Mac CUA 原生介面實測：既有配對保留、未連線／待授權顯示真實狀態且模式不可用；系統名稱顯示為 MacBook Pro，遠端離線方塊清楚標示 DEMO。拖曳放開後與鄰近螢幕邊緣貼齊；修改名稱立即更新，取消完整還原名稱與位置且訊息正確；125% 縮放產生可捲動內容，恢復 100% 後三個方塊完整可見。設定的 Windows 安裝檔入口在 Finder 選中 App Resources 內同版 EXE；配對表單會排除非 ASCII 數字，未滿六碼不可送出，返回保留原配對。測試草稿已取消，未套用任意測試排列、未建立新信任或變更權限。預設桌面視窗已觀察；最小視窗尺寸未完成實際調整驗證。
- 使用者選擇「先完成 Mac 介面驗證」。當時 bridge0 inactive，沒有啟動下載入口或宣稱 Windows 已更新。Windows 0.5 安裝精靈原生操作、單螢幕筆電／多原生 Mac／8 個實體螢幕、實際延伸擷取／解碼、插拔與 Wi-Fi 備援仍待雙機驗收。0.4.4 已通過的輸入法與游標使用者實測保留為歷史證據，不能替代 0.5 新組合驗收。

### 本機續補驗證

- `scripts/verify.sh` 本輪完整通過：114 Rust passed／0 failed／1 subprocess helper ignored（由主測試實際執行）、57 Swift passed／0 failed，包含活動 Mac 桌面偵測 3 項、全 workspace fmt／clippy、完整 session 與模擬模式切換／斷線復原。不是 Windows 原生注入或真影像驗收。最終名稱修正後再編譯並執行 57 Swift，全部通過。
- Mac 原生視窗實際縮到約 641 × 720 points（Retina 圖像 1282 × 1440）；工作區文字換行、下捲至權限、展開教學、切換設定與安裝／IME／配對入口均可使用。高度調整未成功，之後 CUA 明確回報 Mac locked；不宣稱 540 points 最小高度通過。未經完整驗證的分頁容器改動未納入交付，最後保留原有介面。
- 修正連線詳情的品牌寫死提示，改為 Windows 螢幕通用說明，並共用 `monitorName` 顯示自訂／可讀名稱；Swift 編譯與既有名稱測試通過。最後重封成品在 Mac 鎖定後完成，GUI 尚未重新開啟核對；解鎖後需從 dist 重新啟動最後版本。配對／排列／權限未變更。
- 新增 `scripts/check_distribution.py`：strict codesign、ZIP 完整性／檔案集合、必備 runtime／授權告知、最新說明、installer 內嵌 payload、App 所附 installer、唯讀 DMG 掛載與整份 App／Applications 捷徑／Mac 說明／installer 一致性全部通過；最後正常卸載。額外 ZIP 檔案的負向測試被拒絕，沒有安裝、啟動 Windows 或授予權限。產生 `dist/verification.json` 作為成品版本與雜湊紀錄。
- 可獨立執行的本機測試與封裝檢查已完成；尚需最終 Mac GUI／最小高度、Windows 0.5 原生安裝與啟停、雙機延伸／擷取與解碼／故障復原、更多實體螢幕組合及有線／Wi-Fi 效能。正式簽章／公證仍需發行憑證。

成品：DMG 9,277,920 bytes，SHA-256 `2da34019ce7953dd7b9cc92e899541e33d71303c276b23e9852eb145399335c5`；Windows installer 5,889,024 bytes，SHA-256 `5d0fa4a184a4885c5a7edb16b74b4d2721d8e5ebce7bba7872427cbca11c3d18`；portable ZIP 2,311,834 bytes，SHA-256 `6c7e339168fb6b1ecc91f963f9368c21fa4782d54128ae3c25d4edec6d247163`。仍為開發包，Mac ad-hoc／未公證、Windows 未正式簽章。

## 0.4.4 游標接管與 Windows 輸入法，2026-10-13

- 0.4.3 實測結果：使用者確認 Fn 不再中斷共享，但 Caps／Fn 與從 Mac 單按 Shift 均無法切換。輸入法為微軟注音，Windows 本機按鍵可以切換；同時 Mac 游標仍顯示並隨 Windows 控制移動。基本跨兩台 Windows 螢幕與記事本打字已通過，不能擴張為 IME／游標驗收通過。
- Mac 新增可平衡復原的 cursor lease：接管前景、解除實體滑鼠與 Mac 游標連動、隱藏；跨另一個 Windows 螢幕不重複 hide。跨回、停止、擷取失效、傳送失敗及前景被其他 Mac 操作接管時，恢復連動與顯示。僅在仍持有前景時恢復先前的 Mac 程式。失敗的復原保留狀態重試，兩個復原操作都會嘗試；未改 OS 權限。
- 新增 5 個可觀察的 lease 回歸場景（不呼叫真實系統輸入）：重複進入／停止、hide 失敗 rollback、前景／detach 失敗、attach 失敗仍 show 並重試、show 失敗不新增 hide。44 Swift tests passed。首次編譯因 C 巨集不匯入 Swift 失敗，改用 SDK 支援的 CGMainDisplayID 後通過。
- OpenCode 完成本次限定範圍的 Windows helper／native 注入修正。主代理檢查後修正測試的 numpad 8 掃描碼、拒絕低位元為零的映射、補上 Windows／選單鍵 fallback 並移除尚未實測的 IME 因果斷言。native 使用 MapVirtualKeyW MAPVK_VK_TO_VSC_EX、KEYEVENTF_SCANCODE，E0 加延伸標記，零映射／E1 退回 VK；keyup／release_all 共用相同路徑，HeldInputs 成功紀錄與失敗重試不變。
- Windows lib 16 passed／0 failed／1 ignored（subprocess helper 由主測試執行），包含 5 個新編碼場景；all-target clippy 通過。44 Swift tests 再次通過；手動停止提示現在明確顯示停止。兩端封裝進行中；新版 IME、游標隱藏／不移動／返回、Mac 延伸及故障復原仍待雙機實測。使用者已停止舊版控制，尚未以自動化測試宣稱原問題修好。
- Mac 0.4.4-dev 封裝與 strict codesign 通過；Windows 原生 gnullvm 交叉編譯、Agent／installer imports（26／19）檢查通過。installer 5,860,864 bytes，SHA-256 `42e48c3397ff34808eb8b2e724522e36d6f1bdec97dec33dc763a1d3bca26417`。有線介面仍 active；重新開啟 30 分鐘、僅固定 installer 路徑的下載入口，無憑證上傳。Windows 更新與新版真實行為仍待確認。
- CUA 開啟新 App 時回報 Mac locked，無法自動解鎖。已要求使用者自行解鎖並更新 Windows；尚未驗證新版 AX 權限與原生輸入，不繞過鎖定或修改 TCC。
- 使用者確認 Windows 0.4.4 已更新並解鎖 Mac；臨時 installer HTTP 已關閉。CUA 真實有線加密連線回報 2 台 Windows 螢幕、既有排列重新套用。新版 AX 初次拒絕，由使用者移除舊 ShareScreen 項目、重新加入後，CUA 開始控制成功。
- 使用者實體測試回覆「三項都正常」：Mac 游標在 Windows 時隱藏且不跟著移動；微軟注音單按 Shift／Caps／Fn 可切中英文；跨 Latitude／Dell／返回 Mac 後游標與操作正常。這些為使用者回報的端到端原生效果，非 CUA 直接觀看 Windows。IME 與游標接管缺陷已通過本次硬體驗收；Mac 延伸與故障場景仍待後續實測。

## 0.4.3 實機輸入方式鍵碼，2026-10-13

- 0.4.2 的 SDK Fn 63 修正無法處理此 Mac 回報的 179，使用者回報仍失敗，CUA 明確讀到鍵碼 179 停止訊息。補上已觀察的輸入方式事件，消耗 keyUp／重複 keyDown，與實體 Fn 63 的同次回報合併；保留組合鍵／按住修飾鍵保護及原始模式。
- 新增 2 個回歸場景：179 單次與重複事件不停止、63／179 兩種先後順序只切一次。39 Swift tests passed；Mac 0.4.3-dev 打包與 strict 簽章通過。Windows 協定與安裝包不變。
- CUA 重開最新 App，原 pin 與有線 TLS 正常，真實回報 2 台螢幕。新版依然需要 OS 重新承認 AX 權限，已準備設定中的 ShareScreen 項目，要求使用者自行移除並重新加入；沒有反覆嘗試已失敗的單純開關法。實機修正版 Caps／Fn 及 Mac 延伸待授權後繼續。
- 使用者重新加入 0.4.3 後，CUA 開始鍵鼠擷取成功；同一 Windows Agent／已保存排列仍正常。已請使用者分開測試 Caps 與 Fn，區分「仍中斷」與「不再中斷但 IME 快捷鍵不適用」，等待結果。

## 0.4.2 Windows 輸入法與 Fn，2026-10-13

- 實機基本控制已由使用者確認：Mac 觸控板跨 Latitude／Dell／回 Mac、Windows 記事本打字正常。後續使用者明確指出游標在 Windows 時，Mac Caps／Fn 無法切中英文，Fn 讓共享停止；CUA 觀察「此按鍵尚未支援」的停止訊息。
- 原程式只在 flagsChanged 忽略 Fn，keyDown／keyUp 卻因沒有 Windows VK 進入停止分支；Caps 原本送 Windows 大寫鎖定，不等於 IME 模式切換。0.4.2 的輸入手勢層先處理這兩個按鍵，Fn 單按釋放後切換、組合鍵不額外切換、Caps 實體／鎖定事件去重；控制 Mac 本機時仍直接放行。
- 介面新增「Windows 中英文切換」，預設 Shift（微軟注音），可選 Ctrl＋空白、Win＋空白或原始 Caps。選項持久化、舊設定／未知值回退安全預設；控制期間不可改選。送出使用既有 key 協定，Windows 不需更新，未修改 OS 全域快捷鍵。
- 37 Swift tests 通過，含新增 5 項手勢／設定驗證；不合成或注入系統鍵盤。Mac 0.4.2-dev 打包與 strict codesign 通過，CUA 確認新選項可見、舊配對保存、有線 TLS 與真實 2 台螢幕正常、排列重新套用。
- 更新後原權限清單仍顯示 ShareScreen on，但實際 AXIsProcessTrusted 檢查拒絕新 App；已要求使用者在 OS 手動關閉／重新開啟授權，程式保持停止，沒有繞過 TCC。Caps／Fn 原生修正版及 Mac 延伸仍待下一步實機確認；SDK kVK_Function 為 63，本次尚無原始硬體 Fn 鍵碼追蹤，未知按鍵停止訊息現在包含鍵碼以方便判別。
- 關閉／重開開關與重啟 App 後仍失敗。唯讀 TCC 紀錄明確出現 existing code requirement mismatch（舊 `77d089…`、目前新 `8439fc…`），實際程序路徑與新版成品一致；未加入私有 entitlement 或修改資料庫。使用者自行從設定移除舊 ShareScreen 項目並重新加入目前 App 後，CUA 實際點開始控制成功；新快捷鍵選項在控制期間 disabled 正常。等待 Windows 實際切換結果。

## 0.4.1 Mac 鑰匙圈重複提示，2026-10-13

- 使用者確認同一次開啟內，配對／連線反覆要求鑰匙圈。程式路徑顯示 identity、pairing、control connect、discovery probe 原本各自透過 `Identity::load` 呼叫 `get_generic_password`；App 為 ad-hoc 簽章，當時 designated requirement 是 cdhash。簽章造成跨更新授權差異與本次重複讀取分開處理。
- macOS 預設 SecretStore 增加單一 canonical identity 的程序內暫存與並行請求合併；只暫存成功授權結果，內容使用 Zeroizing。每次 Identity::load 仍驗證公開憑證、記錄與 key/cert 對應。未改 Keychain ACL、磁碟秘密、現有身分或 pin；Windows DPAPI 不變。
- Mac lock/sleep 在取消工作後清除並擦除暫存；generation 防止尚未完成的 Keychain 請求把舊結果重新寫入，清除不等待授權視窗。AppState deinit 同樣清除；process exit 由 OS 回收記憶體。這僅針對暫存，不宣稱所有 TLS 內部副本皆可由此清除。
- 針對 session lib、identity/trust、8 個真實 loopback 配對情境：22 passed / 0 failed（含 4 個新的快取行為測試）。首次受限環境的 socket listener 失敗，取得本機測試執行權限後重跑全部通過；未修改產品以跳過測試。
- session all-target clippy／fmt、32 Swift tests 通過。Mac 0.4.1-dev 封裝與 strict codesign 通過；Swift 初次受限編譯快取寫入失敗，允許既有工具鏈快取後成功。
- CUA 已實際退出舊 App、開啟新 App，既有 paired Windows 正常保留；連線成功，手動中斷再連線也成功，兩次皆回報真實 Windows 2 台螢幕，重連未觀察新的鑰匙圈提示。最後畫面仍為已建立加密連線。未錄影、未開始原生鍵鼠。
- Windows 更新完成與主視窗開啟由使用者確認，臨時 installer-only HTTP 已關閉。此次只需更新 Mac；原生輸入、延伸串流與故障復原仍待硬體驗收。使用者尚未確認所有配對操作皆不再提示，跨開發版更新仍可能重新授權。

## 0.4 一次性配對碼，2026-10-13

- 核心採 SPAKE2 + transcript HKDF + directional AES-GCM 公開憑證交換，升級為原有 pinned mutual TLS 後才顯示 Windows 本機允許。配對碼兩分鐘／五次、request token、取消／逾時／拒絕／斷線均有界限。
- Rust 非 Mac adapter：93 passed / 0 failed / 1 subprocess helper ignored（helper 由主測試實際執行）。最後取消／斷線修正再針對 session lib 與 8 個配對網路場景執行通過；包含成功配對後原有控制協定握手、儲存失敗 rollback 與保留舊 pin。
- Swift：32 passed / 0 failed，含新區網位址、配對 port、有線 link-local 選擇且不信任廣播、無效碼不改舊 peer。
- workspace all-target clippy／fmt、Windows gnullvm all-target clippy 通過。Mac 0.4 已封裝、strict 簽章驗證通過。Windows Agent／installer 原生交叉建置與 imports 檢查通過（26／19 個系統依賴）。
- 全 verify 被活動桌面環境擋住：Mac adapter 1 passed / 2 failed（no active displays），CUA 確認 Mac locked。沒有改測試跳過此失敗或繞過鎖定；與配對失敗區分。
- 0.4 新 GUI／雙機快速配對尚未實測，等待解鎖 Mac 並更新 Windows。0.3 已配對身分與一般 TLS 相容，不重新建立或刪除使用者身分。原生鍵鼠／影像仍待驗收。
- 使用 OpenCode v2.0.27 完成 Windows native manager 快速／進階介面，主代理整合核心、兩端介面並驗證。來源與限制見 [PAIRING.md](PAIRING.md)；未宣稱 PAKE 相依或新 bootstrap 經獨立安全稽核。
- 最終 Windows installer：5,856,256 bytes，SHA-256 `8d03f855c1f5353a4d392fd03ddc185c0e4178558ea195c0efb47023e00bf27a`。Portable ZIP：2,301,053 bytes，SHA-256 `7693802a76d4796afd8730af97b39b5ba66387624389857f1b1240d5f2f5ea52`；ZIP 完整性、0.4 guide、PAIRING.md 與 SPAKE2 licenses 都確認存在。

## 實機驗收進行中，2026-10-13

Mac adapter 真實 active display 測試 3 passed；USB4 對端與 20 Gb/s 協商值已列出。有線 HTTP 實際握手與安裝檔傳輸成功，使用者確認 Windows 已安裝且管理視窗開啟。Mac 啟動入口已修正、重新編譯打包並通過 strict 簽章檢查；使用者與 CUA 確認「配對與連線」視窗及本機指紋已顯示。完整經過與現況見 [本次實機紀錄](hardware-runs/2026-10-13.md)。

已完成使用者核對指紋與雙端信任，Mac GUI 實際建立有線加密連線並讀到兩台 Windows 螢幕（含 DELL SE2722H）。發現並修正排列畫布裁切及舊示範提示，29 Swift tests 通過；重開後 GUI 確認三個方塊完整可見，Dell 實際拖曳／復位／套用保存成功。當前 logical geometry 為 Mac 1800×1125、Windows 內建螢幕 1536×864（125%）、Dell 1920×1080（100%）。等待使用者加入 ShareScreen 輔助使用權限，原生鍵鼠、延伸桌面及故障復原尚未驗證；下方 M4 測試表保留當時結果，不能代替本次硬體驗收。

## 最新：M4，2026-10-13，0.3.0-dev

| 檢查 | 結果與實際範圍 |
|---|---|
| Rust tests（排除 Mac adapter） | **84 passed / 0 failed / 1 subprocess helper ignored**；helper 已由主測試以獨立程序執行，非略過驗收 |
| Swift tests | **29 passed / 0 failed**；包含新 GDI 編號重綁、同編號新實體不誤用舊位置、設定及探索提示 |
| Workspace clippy／fmt | 通過，含所有 targets／tests |
| Windows gnullvm clippy | 通過，含 GUI／installer／guardian Windows 程式 |
| Windows Agent／standalone installer | x64 GUI PE 編譯連結成功；Agent 26、installer 19 個 imports 均為 Windows 系統依賴，無額外 C++／unwind 動態依賴 |
| 安裝交易 | recorder filesystem 測試：註冊失敗還原、成功更新保留 ownership、移除保留額外檔案、拒絕 traversal／未標記目錄 |
| 父程序突然退出 | 真實子程序測試：parent exit 21，guardian 繼續重試失敗釋放直到完成；使用 recorder，不是 native SendInput |
| 已配對探索 probe | 真 mutual TLS loopback；未配對拒絕、成功回報已驗證 inventory，沒有 Hello／注入／釋放／控制 session |
| 螢幕 binding | 重複 stable_id 清除；Swift 重枚舉與新裝置位置行為通過；真 EDID 讀取待驗 |
| Mac 開發包 | 已重建，0.3.0-dev，local network usage／Bonjour metadata 已加入；ad-hoc 簽署 |
| GUI／雙機硬體 | **未執行**：CUA 回報 Mac locked，Latitude 沒有可操作連線；不繞過鎖定或授權 |
| GitHub Actions | 原生 MSVC 安裝包流程已更新；**未推送／執行** |

Windows 的 C++／unwind 已靜態連結；portable ZIP 為向前相容保留 libunwind.dll 與授權，但此次 EXE 不依賴它。scripts/check_windows_imports.py 在封裝時檢查 GUI subsystem 與缺失 DLL，先前因新原生 GUI 多出 libc++.dll 的封裝缺口已修正。Installer payload 僅含公開程式、說明與 notices，不包含配對資料／秘密。

尚需實機執行 Windows 安裝／Start Menu／Registry／自動啟動、DPAPI、原生鍵鼠、guardian 鎖定後釋放、HDMI／EDID／IP 變化與 multicast、Mac ScreenCaptureKit／CGVirtualDisplay／VideoToolbox、MF／GDI 與三畫面流程。正式簽章需要 Apple Developer ID 與 Windows code-signing 憑證。這些不是未寫完的 UI 或程式功能；明確驗收條件見 HARDWARE_ACCEPTANCE.md。

以下是先前版本的歷史證據；與最新版本不同之處以本節及 M4_IMPLEMENTATION.md 為準。

## 最新：連接狀態開發版，2026-10-13

本輪新增網路介面／實際端點、RTT、傳送影像速率、OS 螢幕連接類型、同一個 Agent 多 listener、配對路徑 probe、手動切換與本次自動選擇／備援。

- Rust：75 passed / 0 failed（既有全 workspace 非 Mac adapter 74 項，加上新增不同受信任電腦 probe 的負向整合 1 項）。Mac adapter 原有 3 項本輪未重跑；先前無 active display 的環境限制仍存在。
- Swift：25 passed / 0 failed，包括實際唯讀 Mac 介面列舉、IPv4／IPv6 地址解析、未知類型不自動選擇、雙端有線判定、舊 monitor JSON 相容、不同 peer 拒絕與斷線取消重連。未擷取桌面／注入輸入。
- 新 TLS integration：兩個真實 listener 共用 active session；按住鍵時 probe 不釋放，不建立控制權；OS report 更新、RTT 樣本、舊版本不發新訊息、切換先釋放且新 nonce 不重播。負向測試把兩個不同葉憑證同時加入 client pin 集合，候選連到另一台仍以原 leaf identity 拒絕，原控制連線存活。
- Workspace 與 Windows gnullvm all-target clippy 通過；Windows 原生 IP Helper／QueryDisplayConfig helper 已編譯連結。
- 兩端開發成品已重建，Mac 0.2.1-dev；簽章與 ZIP 完整性檢查通過。Windows 是可攜式 EXE 包，不是安裝程式。

**尚未驗證：** 新頁面 GUI 操作、Latitude 原生介面／HDMI 回報、Thunderbolt／USB4 雙機網路、插拔線、Wi-Fi 備援及實際 Windows 鍵鼠釋放。Mac inventory 讀取成功不等於硬體線路驗收。首次 IP、新 IP／新 listener 仍需手動指定，自動選擇限已知 IPv4；線材品牌與實體插孔位置未知。詳細驗收表見 CONNECTION_DETECTION.md。

以下保留 M3／M2 階段歷史證據，新連線功能以本節為準。

# 驗證紀錄

## 0.6.0 工作區、恢復與連接偵測候選，2026-10-15

使用者授權前一輪六項流程／介面改善並加入線材／埠偵測。新增三區工作區、快捷／細調共用速度、保存 Windows 名稱與偏好模式、真實共享邊界綠線與箭頭、錯誤引導、固定安裝位置／權限檢查及 Windows 安裝檔另存。未改寫私人金鑰、TCC 或配對，不啟動公開下載入口。正式固定簽章仍缺合法 identity，新增正式封裝要求旗標，缺 identity 在預檢失敗，不把 ad-hoc 包標為正式版。

AppState 喚醒恢復受既有自動連線偏好控制，手動中斷取消，暫時失敗有限重試，身分／協定／環境／backend 錯誤停止自動恢復；只核對未變更的已套用幾何，不自動啟用控制或串流。Agent 原本在 listener 主迴圈 await 一個 TLS／首訊息握手，阻塞其他 accept 及 supervisor；改為最多八個 pending task，認證後唯一 slot 不跨網路 await 持鎖。隔離真 TLS 測試中，一個停在 TCP 的連線不妨礙正常 mutual TLS、版本取得、監控 tick 或一秒內 shutdown；不能據此宣稱過去所有實機 timeout 的唯一原因已證實。

macOS 系統觀察：SCNetworkInterface 顯示 bridge0 為 Bridge，採橋接標籤而不以 Thunderbolt 名稱當協定。system_profiler 當下回報三個空的 Thunderbolt／USB4 埠；不把 Up to 40 Gb/s 顯示為線材協商速率。HardwareReader 在背景限十秒／1 MiB／64 顯示項目，輸出只保留名稱／埠號／狀態／速率，原始暫存清除，不進入複製診斷摘要。Windows 螢幕連接類型沿用原有資料；尚無所有 Windows USB 插孔或機身位置的通用辨識。

最終 build_all 已通過：127 Rust、102 Swift、5 封裝流程、fmt／clippy、C++ geometry／buffer、Windows imports、release App／strict codesign／唯讀 DMG／ZIP／payload／指南／副本核對；收據與 SHA256SUMS 為 0.6.0-dev。Windows manager 三項既有 clang 警告保留。

Mac CUA 實際驗證：641×720 points 主畫面三區與捲動；模式說明可收合，快捷「快」變為 2.2／0.8、恢復標準 1.5／0.5 並同步設定；Windows 名稱輸入即保存，測試後還原空值；排列顯示三條共同邊界及可讀雙向箭頭，沒有修改既有排列。安裝檔另存取消與實際匯出到隔離 tmp 資料夾通過，副本與當時 installer 收據 SHA256 完全一致，測試副本已清除。硬體刷新實際顯示三個空 Thunderbolt／USB4 埠與最後觀察時間，不顯示未連接的最高能力為協商速率。最終介面工具有兩次 ScreenCaptureKit -3811，重試原生 AX 正常；不是 ShareScreen 首幀／串流錯誤，不以此改產品。最後版本主畫面已重新開啟。

實際 code-signing 身分唯讀計數為 0，成品仍 ad-hoc／未公證，最終 AX／capture preflight 待認可；未要求目前不在 Windows 身邊的使用者立刻重授權。正式固定簽章仍缺憑證；Windows 0.6.0 原生更新與睡眠／插拔恢復、實際兩端路徑及原返程／速度待雙機驗收，不宣稱已實機通過。

Windows 目前不在使用者身邊，雙機喚醒／插拔／速度／原本跳回問題待實測，不以測試或安裝包取代。

## 0.5.8 小縫隙與操作速度候選，2026-10-15

實際新排列中 Mac 右緣 2927、Latitude 左緣 2939，相隔 12 個邏輯點；兩者仍透過上方 Dell 連通，所以整體驗證通過卻不能直接側邊跨越。精確幾何回歸先重現舊吸附保留 2939，修正後貼至 2927、核心雙向路由通過，並保留上方接觸、避免重疊及不誤吸遠距離。11 項 arrangement_boundaries 通過。Swift 新增小縫隙提示／一鍵貼齊／取消與套用保存，以及獨立游標／捲動速度、細微位移累積與舊設定相容，91 項 Swift 通過。完整 build_all 通過：126 Rust、91 Swift、4 封裝流程、C++ geometry／buffer、fmt／clippy、Windows imports、release App／strict codesign／唯讀 DMG／ZIP／payload／指南／副本核對，收據 0.5.8-dev。CUA 實際調整游標 1.6×／捲動 0.4×，保存及重開後兩者仍保留；恢復建議值後實際保存 1.5×／0.5×。排列的 12 點提示、貼齊消除提示及取消還原皆操作通過；最終套用前 Mac 鎖定，保存仍 x2939，未宣稱已套用。新簽章實際 AX／capture 待授權，已請使用者解鎖並重新認可。使用者完成新版授權後實際 AX／capture 允許、曾成功連線；後續 Mac 睡眠停止，重連握手逾時，待 Windows 重啟共享。期間原生「貼齊此邊」→「套用」顯示保存成功，唯讀 config 確認 Windows x2927、Mac／Dell 不動，速度 1.5／0.5。雙機直接返程與偶發跳回仍待驗收；Windows 0.5.7 可沿用。

## 最新：M3，2026-10-13

| 檢查 | 結果與範圍 |
|---|---|
| Rust 格式與 workspace clippy | 通過，含 tests |
| Rust tests，排除 Mac adapter | **69 passed / 0 failed**，包含兩條真 TLS 與模擬繪製 |
| Mac adapter 桌面偵測 | 完整 verify 在此受阻：2 項回報 no active displays，1 項純邏輯通過；未改成假成功 |
| Swift tests | **20 passed / 0 failed**，編譯原生擷取與 UI；測試不錄影、不建立虛擬螢幕 |
| Windows native decoder／metadata | x64 release 已連結，Windows target clippy 通過；執行與真實解碼待實測 |
| Native GUI、雙機 1080p 畫面、效能 | **未驗證**；目前無法存取活動 Mac 桌面與 Latitude |

M3 新增測試覆蓋：每幀 SPS/PPS/IDR 與最新單槽、binary frame 的大小／重播／錯誤 stream，真正第二條 mutual TLS 的 peer／nonce／一次性 grant 綁定，以及必須等模擬 paint 才能 commit、停止回到 Windows、拒絕被覆蓋 monitor input；內建或角色未知的 target 即使繞過 client 檢查仍不會開啟 receiver。模擬 paint 不等於 Windows GDI 驗證，微小測試 NAL 亦非正式 H.264 decoder 測試。

Swift 新增 Annex B 轉換／截斷拒絕、邏輯排列到獨立 native display 的端點映射、Mac 視窗拖曳跨越 Windows 區域而保留控制。實際 ScreenCaptureKit、VideoToolbox、CGVirtualDisplay 與 MF decoder 尚需雙機驗收。

Windows 使用 QueryDisplayConfig 辨識 friendly name 與內建／外接；未知角色與內建面板拒絕串流。實際依賴包含 Windows 系統 MFPlat/ole32/GDI 及已附的 libunwind.dll；沒有引入第三方解碼器。Mac 套件保留 VirtualDisplayKit private declaration 的 MIT license、attribution 和固定來源 revision。

目前只交付 1080p30 開發版，不能以目標 fps／延遲代替量測。原生螢幕與三螢幕游標行為，以及安裝／簽章／自動啟動仍需後續驗收。

## 歷史：M2

2026-10-12，M2 整合版本。以下區分程式測試、平台編譯與硬體實測。

## 已執行

| 驗證 | 結果與範圍 |
|---|---|
| `bash scripts/verify.sh` | 通過：格式、clippy、Rust、Swift、sim |
| `cargo test --workspace` | **67 passed / 0 failed** |
| `swift test` | **17 passed / 0 failed**；原生 executable 連結成功 |
| `cargo clippy --workspace --all-targets -- -D warnings` | 通過，含測試 |
| Windows target clippy | 通過，`x86_64-pc-windows-gnullvm`，含 Agent、DPAPI 與 tests |
| Windows release 交叉建置 | 已成功產生 x64 PE console executable；不是 Windows 執行驗收 |
| Windows 相依元件檢查 | EXE 需要 libunwind.dll；套件附上 x64 runtime，其餘匯入為 Windows 系統 DLL |
| macOS 最低版本連結 | 設定 MACOSX_DEPLOYMENT_TARGET=13.0；修正 ring C 物件原先使用主機 SDK 版本的警告 |
| 原生 GUI 工具 | 先前開啟 App 逾時，本次列出 App 亦在 10 秒逾時；**GUI 操作未完成** |
| Windows 實機、Mac → Windows 鍵鼠、三螢幕端到端 | **未執行** |
| Keychain／DPAPI 真實配對操作 | **待實機驗收**；transport tests 使用測試記憶體金鑰 |
| GitHub Actions | 設定已更新，**未推送或執行** |

67 項 Rust 測試涵蓋 36 項核心／排列／原生路由、3 項 Mac adapter、8 項協定、15 項 session、2 項模擬及 3 項 Windows 輸入邏輯。Swift 17 項包含設定存讀、取消、重啟保留排列、實體 keycode → VK、緊急快捷鍵、已驗證 Windows inventory 的 DPI／幾何轉換，以及連線輪詢保留操作／權限錯誤訊息。

## M2 連線測試證據

Session tests 建立兩組真正自簽 TLS 身分，走實際 TCP loopback + mutual TLS 1.3；注入端為 recorder，不操作系統輸入。測試不變更 Keychain／DPAPI。涵蓋：

- 正常 Hello／Capabilities／監視器資訊與 move、button、key、scroll、release-all。
- 未知憑證、未信任、錯誤指紋、被替換的憑證／公開 metadata 與受保護金鑰不符。
- 200 次 move 期間穿插高頻心跳，驗證事件順序與數量；曾發現心跳序號插隊，現改由 writer 分配序號。
- 按住 Ctrl 時斷線、釋放失敗重試、重連成功；驗證舊重試不釋放新 session 按鍵。
- 活躍 peer 撤銷後釋放、重新連線拒絕。
- 心跳失效與模擬鎖定撤銷；Mac 主操作迴圈停止回應時，即使 TLS 心跳持續仍關閉 session 並釋放按鍵。
- 重播、錯誤 nonce／generation、越界及未選取 monitor、重複 Hello，驗證無 key/move 注入並釋放。
- 超過 16KiB frame、半包靜默、隊列滿載撤銷、release-all 後不能直接送次級輸入。

TLS 簽章由 rustls/ring 驗證，僅啟用 TLS 1.3。fingerprint pinning 模式不另外強制自簽憑證有效期／DNS 名稱；應以撤銷／重新配對輪替身分。這是設計範圍，非公開 CA 驗證模式。

## 成品與可重現建置

`make_app.sh` 先建置所有 static archives 與 Swift，再封裝 `dist/ShareScreen.app`；`make_windows.sh` 建置 Windows x64 EXE 並附 libunwind.dll、授權文字與操作說明，產生 `dist/ShareScreenAgent-Windows-x64.zip`。成品均為開發版；Mac 使用 ad-hoc 簽章，非 Developer ID／公證。

Windows 工具鏈採 [官方 LLVM-MinGW 20261006 release](https://github.com/mstorsjo/llvm-mingw/releases/tag/20261006) 的 macOS universal UCRT archive；本次下載 SHA-256 與官方 metadata 核對為 `a7a19b11048e89372637d26279cdb7c430ed3cf8c1e224310421312bf986ebf6`。使用 Rust `x86_64-pc-windows-gnullvm`，避免 GNU target 需要 GCC runtime 的不相容問題（[LLVM-MinGW 維護者說明](https://github.com/mstorsjo/llvm-mingw/issues/551)）。0.7.0 起工具鏈預設位置為 ~/Library/Caches/ShareScreen/toolchains/llvm-mingw-20261006-ucrt-macos-universal，不是專案依賴；SHARESCREEN_LLVM_MINGW 可指定其他位置，缺少時 build_all 顯示下載來源與 SHA-256。Windows MSVC 原生 build 在 CI 有設定，尚未執行。

本次封裝已通過 `codesign --verify --strict`；Windows ZIP 包含 EXE、libunwind.dll、使用說明與 dependency notices。

## OpenCode 工作與限制

OpenCode 建立 session、TLS、身份、信任與初步 tests；因外部服務 DNS 錯誤中斷。主代理補齊 Windows CLI、Swift 原生控制與整合、實際憑證／金鑰比對、固定讀取期限、輸入序號順序、斷線後 active slot、待釋放重試與回歸測試。

額外的 OpenCode 只讀檢查遭自動核准審查拒絕：審查認為尚未明確授權將可能敏感的原始碼傳至外部目的地。該步驟沒有執行，改以本機檢查與測試驗證；沒有繞過核准。

M2 當時尚未實作影像；M3 與後续日常功能的最新狀態以本文最上方 M4 紀錄為準。試用見 QUICK_START.md，最終行為驗收見 HARDWARE_ACCEPTANCE.md。不能把 recorder 的 release 呼叫等同於 Windows 原生釋放成功。

## Windows 接收端閃爍候選（2026-10-14）

使用者回報 Dell 在靜止時也於黑畫面／正常畫面交替。原 WM_PAINT 在可見 DC 每幀 FillRect 再 StretchDIBits；候選改為重用离屏 32-bit DIB 畫布，完成影像與黑邊後單次 BitBlt，且僅成功顯示後回覆 painted_id。畫布上限 256 MiB，配置／呈現失敗結束接收；尺寸改變時替換，退出時釋放 GDI 資源，原解碼／加密與 watchdog 路徑保留。

- 主機 C++ 比例／畫布尺寸檢查通過，涵蓋 1080p、4K、8K、256 MiB 邊界及無效／過大尺寸。
- video_transport 四項測試通過：首幀提交／停止與隱藏輸入保護、綁定且單次使用的授權、無效目標拒絕、多解析度接收目標。測試 receiver 為 recorder，不是 Windows decoder 或視覺驗證。
- Windows Agent／安裝程式交叉建置及 imports 檢查通過；既有 manager.cpp 的三項警告保留，receiver.cpp 無新增編譯警告。ZIP、嵌入 payload、runtime、notices、VERSION 與目前指南逐位元核對通過。
- 目前僅 Windows 修正版更新：dist/windows-verification.json 為分階段收據，完整 verification.json 已撤下；Mac App／DMG 是修正前完整封裝，待實機確認後再一致封裝。没有將舊收據保留為最新驗證。
- 有線安裝檔入口僅 /setup.exe，30 分鐘；Mac 自取符合修正版 SHA-256，其他路徑 404，不能代替 Windows 下載及更新證據。已請使用者更新 Windows 0.5.2 並啟動共享，閃爍、拖曳／鍵鼠尚待實測。

## 0.10.0-dev 雙機測試

- 本機 149 項 Rust、197 項 Swift、6 項封裝流程測試通過，Windows x64、Mac 簽章、DMG 和安裝包核對完成。其後新增的 paired_hosts 為手動測試，另行編譯和執行。
- Latitude 5430 在 SSH 背景工作階段執行 3 項 clipboard_sync、6 項 video_transport，全部通過。兩組均使用測試替身。背景只能辨識 WinDisc；一般權限桌面工作執行新版 displays 確認內建面板、HDMI Dell SE2722H 均為 1920×1080。
- 兩台實體電腦各執行 paired_hosts，測試身分只交換暫時公開憑證，透過 SSH 回環轉送完成 mTLS 與合成純文字往返，兩端輸入及影像方向均停用。未操作系統剪貼簿或注入桌面事件。
- USB4 P2P 協商 20 Gbps。Windows 至 Mac 的 ping 成功，臨時測試埠雙向直連逾時，指定 Mac 有線來源後 TCP connect 仍逾時。Windows 有線介面屬公用網路。未變更路由、防火牆或原有配對。未測正式服務埠與實際影像、游標及系統剪貼簿。

### 0.14.6 雙向鍵鼠與切換模式（待實機驗收）

- Mac 未授權、僅剪貼簿、舊版或重連時，Windows 模式按鈕不可使用。開放本次切換後，兩端都能請求切換並看到一致的結果。
- 將控制游標留在 Dell 中間及靠近四角處，從另一端切換兩次。確認同一台實體顯示器上的相對位置，重試串流後仍要正確。停止控制、斷線時恢復本機。
- Mac 延伸中，以 Windows 端 USB 或無線鍵鼠，沿各段藍邊進入 Mac 主畫面及延伸畫面，在空白文字視窗測試點擊、打字、Shift 選取、滾輪及拖曳。確認鍵盤不再送給背景 Windows 視窗。移回 Windows 後確認鍵盤回到 Windows。
- 按住 Shift 或滑鼠按鈕時失焦、按 Esc、停止控制或斷線，檢查沒有卡鍵。確認舊授權與待處理模式要求不會帶到下一次連線。

### 0.14.7 一致性驗收

- Mac 和 Windows 在首頁與螢幕頁檢查同一組操作，包含切換中不可重複送出、目前模式勾選及舊版提示。
- Mac 未允許 Windows 切換模式時，單獨要求雙向鍵鼠。確認 Mac 可拒絕、Windows 可取消邀請，核准後雙向狀態正確。從任一端停止雙向控制，驗證原有畫面和鍵鼠仍可用。
- 實機需分開量測閒置、捲動與跨屏期間的 CPU 和輸入延遲。計時器頻率與自動測試不代表硬體實測值。

### 2026-12-17 反向分享與捲動

Mac 0.14.3 既有連線，Dell 顯示 Mac 延伸。30 fps 七次取樣，Mac 擷取 19.7–29.1 fps，Windows 接收與提交 18–29 fps。改為 H.264 1080p 60 fps 後首次啟用 2321 ms，使用者確認 Herdr 捲動與拖曳明顯改善並要求保留。獨立 11 秒 AppKit 捲動測試穩態 Mac 擷取 57.1–58.1 fps，Windows 回報 9–10 fps。兩組負載不同，無法直接比較。舊版 Mac 送出只代表入列，兩端數據差距仍需在新版量測。

0.14.8 待實機確認兩端排列授權、拖曳與拒絕、舊草稿失效，Windows 選取已啟用的虛擬螢幕，Mac 收到影像、拔線時停止、反覆開始後不復用舊幀，以及鎖定／關閉時釋放資源。用相同測試視窗比較兩端連線寫入與接收幀率。

### 2026-12-17 0.14.9 角色首頁

- 使用者提供的 Windows 0.14.8 首頁同時顯示主控與接收操作。0.14.9 將兩者分開，並收合已配對狀態的首次配對欄位。
- Mac 已實際安裝並從首頁切至接受控制。已配對裝置與 Thunderbolt 位址可選，勾選接收畫面後提示同步變更。228 項 Swift 測試通過，最後文案修正後另跑 3 項 WorkspaceLayoutTests 通過。
- Latitude 的 SSH 工作階段執行 native/tests/workspace.cpp。原生控制項使用模擬狀態，逐頁切換、檢查角色和配對欄位。首次發現設定頁說明與按鈕重疊 1 像素，修正後 71 個控制項、0 錯誤。這不是使用者互動桌面截圖驗收。
- Windows 驗證 Virtual Display Driver 26.12.3 x64 套件與簽章，但 PnP 未信任發行者，未新增驅動，未變更系統信任。

兩端已核對 0.14.9。Windows 互動桌面已由使用者確認首頁顯示兩張角色卡、配對碼預設收合。Mac 在 Thunderbolt Bridge 僅允許本次連線，觀察到 Latitude 的兩條已建立連線及「Windows · 分享畫面」視窗，表示首幀通過尺寸檢查並解碼。這項結果不包含獨立虛擬輸出或端到端延遲量測。

使用者確認 Windows 分享實體 Dell 到 Mac 的捲動及拖曳正常。回到 Mac 主控後，Windows 編輯器自動吸附並送出提議，Mac 收到並拒絕。比較拒絕前後儲存的三個座標完全一致。已撤回本次切換授權並恢復 1080p60 Mac 延伸。

調速修改前，USB4 捲動測試三次取樣的 Mac 編碼入列為 47.2、51.7、53.2 fps，完成連線寫入 9.4、9.3、9.2 fps，Windows 收到和提交呈現 10.0、8.9、9.1 fps。額外的 TCP 合成流量測試逾時，無法判定原因。調速修改後 230 項 Swift 測試通過，DMG 與內附 EXE 驗證通過。現有安裝尚未套用此次調速修正，需再測實機。詳見 [編碼比較](CODEC_BENCHMARK.md)。

### 2026-12-17 0.14.10 有序影格

- 175 項 Rust、232 項 Swift 測試通過。雙向 TLS 整合測試使用模擬接收器，60 個影格依序送達，首幀為相依幀時遭拒。Mac 另以實際 VideoToolbox 逐幀解碼合成的 180 張 H.264 畫面。Latitude 的獨立 Media Foundation 編碼測試處理 65 個合成影格，輸出 65 個壓縮影格。兩項單端測試沒有涵蓋反向分享的完整顯示路徑。
- 兩端 0.14.10-dev，USB4，Dell 1080p60。手動 H.264 低延遲模式，使用相同的 11 秒捲動視窗，三次取樣的實際寫入為 55.1、54.8、55.1 fps，流量為 4.5、4.1、4.0 Mbps。Windows 收到 57.1、55.4、56.0 fps，提交呈現 58.1、55.4、56.0 fps。兩端採樣時間窗不同，沒有量測面板掃描或端到端延遲。使用者確認測後自行切回 Windows 模式。
- 自動模式首次失敗後顯示誤導的排列提示。Mac 修正為編碼回退時保留同一個虛擬顯示器，重新跑過 232 項 Swift 測試及成品核對。
- scripts/compare_video_links.py 在本機回環以 16 KiB、60 Hz 測試確認往返。TLS/TCP 中位數 0.51 ms、p95 7.24 ms，aioquic 可靠串流中位數 2.82 ms、p95 18.82 ms。僅代表兩種測試實作。Wi-Fi 直連測試逾時，不能外推實際無線連線效能。
- 重新安裝 Mac 回退修正版後，Windows 初始 HEVC 啟動回報 0x80004002，自動改用 H.264，2470 ms 內延伸成功。重新取樣寫入為 57.3、57.0、56.4 fps，Windows 提交呈現均為 57 fps。
- Latitude 的 Media Foundation HEVC 解碼器可列舉、可啟動，查詢 ICodecAPI 回傳 E_NOINTERFACE。IMFAttributes 設定低延遲與輸入類型均成功。實際解碼測試送入 12 幀後解碼至第 11 幀，首幀需等待下一個輸入。Windows 新版已加上屬性設定路徑，Mac 在靜止時補送更新，233 項 Swift 測試通過。
- Latitude 實機使用 DesktopAVC 編碼 65 張 1920×1080 移動色條，在 Mac 核對檔案 SHA-256 後交給 WindowsAVC 解碼，65 張皆成功且尺寸一致。此次以檔案傳送，未涵蓋即時桌面擷取、網路與接收視窗。
- 0.14.10-dev HEVC 修正版。Mac 已比對執行檔並驗證簽章，Windows 執行中檔案 SHA-256 與封裝來源一致。USB4 自動模式首次以 HEVC 1080p60 啟用，2332 ms 就緒。11 秒捲動樣本三次讀值依序為 Mac 寫入 51.9、56.6、56.7 fps，Windows 收到 52、57、57 fps，提交呈現 53、56、57 fps，近期流量 5.6、5.5、5.5 Mbps。

### 反向分享與雙端介面核對

- Latitude 選擇 Dell，Mac 在 Thunderbolt Bridge 收到兩條來自 Latitude 的連線，接收視窗標題為「Windows · 分享畫面 · H.264」。使用者確認拖曳及捲動同步順暢。未測量反向實際幀率。
- 初次測試發現 Windows 可分享畫面時跳過控制視窗，Mac 接收時選單誤用主控端的未連線狀態。兩項已改程式，須另驗新版。
- Windows 主控端已配對時，IPv4 留空按「連線到裝置」會以 DNS-SD 搜尋所選指紋，優先有線，連線仍核對 TLS 身分。初次配對或探索受阻可手動指定。此項不會自動授予控制。

| 分頁 | 兩平台目前差異 |
|---|---|
| 首頁 | 角色名稱一致。Mac 可設定自動尋找，Windows 由位址留空觸發。 |
| 螢幕 | Mac 套用排列，Windows 可提案。Windows 分享既有輸出，Mac 能自建虛擬輸出。 |
| 裝置 | 雙端可配對及撤銷。Windows 手動匯入憑證與撤銷放在進階區。 |
| 設定 | Windows 尚無 Mac 的游標加速、反轉捲動及修飾鍵設定。兩端權限及啟動方式不同。 |
| 診斷 | Mac 提供正向影像幀率與啟動耗時，反向視窗目前只顯示編碼名稱。 |
- 自動探索修正版已裝到兩端，Windows 執行檔 SHA-256 與封裝一致。Mac 在 Thunderbolt Bridge 等待時，選單顯示「接收端 · 等待連線」。本機 DNS-SD 查詢取得 335 位元組的回覆，Windows 解析邏輯可識別其中的配對指紋與服務埠，並拒絕不符接收位址的來源。這是本機回覆解析驗證。
- 首次接收等待兩分鐘後逾時。重新啟用接收後，使用者確認 Windows 留空 IPv4 自動連上並出現主控鍵鼠視窗。Mac 觀察到一條 USB4 控制連線，選單列正確顯示「接收端 · 對方已連線」。另一次獨立 UDP 查詢逾時，單次連線成功不能推論所有網路皆能探索。
- 再次開放接收時，單次畫面權限會重設。只開放鍵鼠時沒有螢幕選單。重新勾選接收畫面並授權後，使用者確認有選單及畫面，Mac 顯示 H.264 視窗。其後連線已結束，原因未確認。
- Windows 切換本機輸入法不會同步改變 Mac 輸入來源。新增遠端單按 Shift／Caps Lock 切換已啟用的 ABC／注音。234 項 Swift 測試通過。Mac 端直接呼叫切換邏輯確認注音 → ABC → 注音，已恢復原狀。

### 2026-12-18 雙機驗收

新流程見 [雙機驗收說明](../scripts/dual/README.md)。測試端以 SERVER READY 確認信任資料已載入，使用獨立的臨時身分、模擬剪貼簿和動態連接埠。以下時間含啟動。

| 測試 | 結果 |
|---|---|
| Mac 本機回環 | 通過，0.57 秒 |
| Latitude 本機回環 | 通過，1.80 秒 |
| Latitude → Mac USB4 | 通過，1.10 秒 |
| Mac → Latitude USB4 | 5.76 秒後失敗，handshake-timeout:tcp |

有線網路是 Windows 公用設定檔，查到正式 Agent 的允許規則。沒有修改防火牆，也沒有證實逾時由防火牆造成。此結果不代表正式程式連線狀態。

Windows 設定增加相對跨屏加速、反轉捲動、交換 Ctrl 與 Win。Latitude 隔離視窗檢查 74 個控制項，確認配對、角色、各頁設定、鍵鼠限定提示、畫面允許時的分享按鈕和重疊皆通過。這是以模擬狀態操作原生控制項，未測真實桌面輸入。

### Latitude 反向控制與自動探索複測

Windows 在 IPv4 留空時曾顯示找不到裝置。Mac 重新允許接收後，手動輸入 USB4 位址可建立連線，使用者確認控制視窗出現，Mac 也看到 53001 已建立連線。另兩次探索查詢有回覆。這些結果無法判定原本失敗的唯一原因。

Windows 新建置將搜尋時間從約 2.1 秒延長到最多 15 秒，提供倒數和取消，優先採用有線回覆。Windows 函式庫測試 25 項通過、1 項略過，協調腳本測試 3 項通過。兩端封裝檢查通過，安裝檔已傳至 Latitude 且 SHA-256 相符。傳輸完成不代表已安裝或通過自動探索驗收。

Windows Codex 回報 STEP_2_START_TIMEOUT。第一輪測試框未收到點擊，無法判定反向鍵鼠。新版測試框最多等待首次點擊 10 分鐘，之後限 4 分鐘完成，僅記錄步驟結果。

第二輪實機測試框依序記錄 PASS click、edit、shift_zh、shift_abc、caps_zh、caps_abc。已確認反向點擊、英文編輯及兩種按鍵切換輸入來源。輸入來源切回 ABC 和 Shift 組合鍵輸出正確分開判定。

第二輪測試框最後記錄 INCOMPLETE shift_chord，未確認大寫輸出。

### 一鍵隔離驗收

Mac 透過 SSH 自動同步 Latitude，無需 Windows Codex 對話。實跑 Windows 原生視窗模擬通過，Mac 回環 0.56 秒、Windows 回環 1.64 秒、Windows 主動連線 Mac 1.18 秒通過。這三條路徑均核對合成鍵鼠事件順序、釋放及剪貼簿回覆。Mac 主動連線 Windows 隔離測試埠在 5.90 秒後失敗，客戶端為 handshake-timeout:tcp，服務端只記錄 release_all。整輪退出碼 1。沒有調整防火牆或中斷正式連線。詳見 [自動驗收說明](../scripts/dual/README.md)。

### 公用 USB4 與互動桌面複驗

- 同一 Windows 測試執行檔雜湊 0373d778 開頭，原先 Mac 主動連入動態 TCP 埠逾時。以限縮至應用程式、USB4 網卡、兩端位址和單一測試埠的暫時規則複驗。第一次規則清理等待失敗，已移除並改為監控程序退出。後續兩輪四條路徑全通過，均核對移除成功。最近一輪 Mac → Windows 含啟動和規則準備 9.11 秒，Windows → Mac 1.19 秒。正式 53001 未變更。
- Windows 正式控制視窗 → Mac 專用文字框自動操作確認 click、edit、Shift 與 Caps 雙向切換、Shift＋D 全通過。此輪在 UI 更新前完成，使用視窗訊息，沒有驗證實體鍵盤驅動。
- 自動更新 Windows 後核對 Agent 的 SHA-256 前八碼 4e50f8d6。透過正式視窗確認手動位址展開收起、五頁導覽、接受控制、已選的 Mac 模式、排列入口、設定、診斷及返回首頁。
- Mac 正式工作區自動連線、恢復延伸和鍵鼠控制。首次就緒 1870 ms，1080p60 HEVC 動態捲動測試期間三次 Windows 提交呈現為 53、58、52 fps。未對實體螢幕取像，未驗證 Windows 本機應用程式收字或主觀畫質。各階段分別執行，未從頭到尾一次執行 accept.sh。
- 幀率自動判定複驗為 50、54、54 fps。結束時檢查 Windows 臨時桌面工作與測試規則皆為零，正式 USB4 通道兩條已建立。

### 最新雙機完整驗收

Windows 更新後執行檔 SHA-256 為 1cf58364587d6e8a798e65794c11b85426950e02d776115c7e5413bbd0ac9282，與封裝內容一致。統一五頁導覽、角色和顯示模式選擇、狀態標籤、設定分組及手動位址提示。Windows 使用 Win32，Mac 使用 SwiftUI，保留各平台權限及原生按鍵差異。

第一次執行在 Mac 單次確認視窗消失後誤報失敗。調整為再次檢查等待連線與停止共享控制項後，從頭執行 bash scripts/dual/accept.sh --temporary-rule，退出碼 0，最後輸出 PASS complete desktop suite。

- Windows 原生介面隔離檢查與四條測試路徑通過。Mac 到 Windows 含啟動與臨時規則 7.72 秒，Windows 到 Mac 1.10 秒。
- Windows 空白 IPv4 自動找到 Mac，正式控制視窗送出的點擊、編輯、Shift、Caps Lock 和 Shift+D 通過。反向文字框印出 IMK 訊息，輸入來源和文字結果仍均符合預期。
- 自動切回 Mac 主控，啟動 Dell 1080p60 HEVC，首次成功 1231 ms。Windows 介面驗證模式選取、排列入口、設定及診斷。Mac 從設定的左側共同邊界進入 Windows，標準 EDIT 控制項確認 abxc，再返回 Mac。
- Windows 提交呈現的三次取樣為 21、55.1、51 fps。保留連線複測為 45、50、54.9 fps。確認持續有畫面提交，不表示穩定達到 60 fps。沒有測試真正藍牙硬體、Windows 中文組字或目視畫質。
- 結束時兩條正式 USB4 連線正常，臨時工作和防火牆測試規則各 0 筆。
