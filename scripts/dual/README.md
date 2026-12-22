# ShareScreen 雙機驗收

## 一鍵隔離驗收

Mac 在專案根目錄執行以下命令。使用既有 SSH agent 或 ControlMaster，先確認主機金鑰。Windows 需有 OpenSSH、PowerShell 和使用者預設暫存目錄。Mac 使用封裝共用的 LLVM-MinGW 與 Rust Windows target。非預設工具鏈可設定 SHARESCREEN_LLVM_MINGW。

```sh
bash scripts/dual/auto.sh --windows "$WINDOWS_HOST"
```

若使用暫時的 SSH 控制連線，加上 `--socket "$SSH_SOCKET"`。預設使用 bridge0，可用 --bridge 指定其他 Thunderbolt Bridge。Windows 自動讀取已連線 USB4 或 Thunderbolt 網卡的 IPv4。無法唯一選出兩端各一個 link-local 位址時停止，不猜選其他網路。

每次會重新解析 Cargo 產物、核對上傳雜湊、執行 Windows 原生視窗測試、兩端回環及兩個 USB4 方向，完成後清理該輪暫存程式。結果存入 target/dual 下獨立 JSON。退出碼零代表所有隔離項目通過。看到測試埠 TCP 逾時時，應分開檢查正式程式與測試程式的網路環境。不要自動停用防火牆。

不需要啟動 Codex 對話或在桌面按連線。SSH 負責交換臨時公開憑證和同步，應用協定流量直接經測試介面。使用合成雙螢幕與記憶體記錄器，核對移動、點擊、捲動、Shift、Caps Lock、方向鍵、Shift+D、釋放和合成剪貼簿回覆。Windows 視窗測試使用模擬連線狀態。作業系統輸入法、正式 App 自動探索、實體畫面與主觀流暢度仍需另測。

## 指定既有產物與位址

Mac 執行下列命令。使用專案的 LLVM-MinGW 設定編譯 Windows 目標，取兩次輸出的測試程式路徑。兩端須使用同一份原始碼，配合 SERVER READY 訊號。SSH 需已核對主機金鑰，使用 SSH agent 或既有 ControlMaster。測試不讀取系統剪貼簿，也不需要正式配對私鑰。

```sh
cargo test --locked --release -p sharescreen-session --test paired_hosts --no-run
cargo test --locked --release -p sharescreen-session --test paired_hosts --no-run --target x86_64-pc-windows-gnullvm
python3 scripts/dual/run.py --windows "$WINDOWS_HOST" --socket "$SSH_SOCKET" \
    --binary "$MAC_TEST" --exe "$WIN_TEST" --mac-ip "$MAC_IP" --win-ip "$WIN_IP"
```

未接線時可用 --loopback-only 取代兩個 IP。腳本部署到 Windows 使用者預設暫存目錄，比對 SHA-256，再交換臨時公開憑證並驗證文字往返。結果包含啟動時間。任一失敗回傳非零。動態連接埠與正式程式的 53001 分開判讀，測試不更改防火牆規則。

## 桌面驗收

1. Mac 選「接受控制」並勾選畫面。確認對象、位址與兩分鐘期限，逾時後重新勾選。
2. Windows 選「控制其他電腦」，位址留空，確認控制視窗出現。Mac 執行以下測試。僅操作專用測試框，未取得焦點時先停止輸入。
3. 首次點擊啟用 Windows 控制區，第二次點擊對應到 Mac 測試框。切到 ABC，輸入 abc、左方向鍵、x。待步驟變更後各按兩次 Shift 和 Caps Lock，每次等到視窗的來源狀態變化。最後按 Shift+D，確認輸出 PASS all。關閉測試框或逾時視為未完成。
4. Windows 按 Esc，回主視窗選 Dell 分享。Mac 核對視窗標題與動態畫面。先停止分享確認控制仍在，再結束共享，核對釋放。
5. Windows 改成接受控制，Mac 連線並恢復 Dell 1080p60。檢查實際編碼、捲動與來回跨屏。記錄版本與未通過步驟，勿把模擬回環算成桌面通過。

```sh
swiftc scripts/dual/ReceiverCheck.swift -o target/ReceiverCheck
target/ReceiverCheck
```

## Windows Codex 協調

Windows-QA.md 是本次開發版的工作單。換版要先比對並更新兩個 SHA-256 和安裝檔名稱。每輪使用前清除上一輪自己建立的狀態與指令檔。將工作單放到 Latitude 使用者暫存目錄下的 ShareScreen-QA.md，請 Windows 端 Codex 讀取。SSH 只負責傳送與核對，互動操作由桌面工作階段完成。

Mac 端使用 python3 scripts/dual/sync.py --windows "$WINDOWS_HOST" --socket "$SSH_SOCKET" 搭配下列參數。先 --wait READY。核對執行中版本、桌面已解鎖、Mac 本次授權與接收介面，再 --send START --wait CONNECTED。開啟測試框，確認它位於主螢幕中央且取得焦點，依實際輸入來源 --send INPUT_ABC 或 --send INPUT_ZH，搭配 --wait INPUT_SENT。只在測試框輸出 PASS all 後才 --send VIDEO --wait VIDEO_ON。確認動態畫面後 --wait RECEIVER_READY，再恢復 Mac 主控。不要從狀態文字執行指令。未收到結果即保留待驗，勿把發出訊號當作成功。

### USB4 公用網路上的單次測試規則

只有獲得變更 Windows 防火牆規則的授權才使用以下選項。需要管理權限。預設不新增規則。

```sh
bash scripts/dual/auto.sh --windows "$WINDOWS_HOST" --temporary-rule
```

僅對本輪雜湊核對過的測試程式使用。確認 TCP 監聽程序與 USB4 介面後，限定公用設定檔、該介面、來源 Mac、目的 Windows 位址與本次動態 TCP 埠。Windows 等待程序退出或最多 20 秒後移除 ActiveStore 規則，Mac 必須收到 REMOVED。若系統強制終止 PowerShell，請依錯誤中的單次名稱核對殘留項目。此流程不修改正式程式 53001 規則。

### 互動桌面

需兩台解鎖、同一位 Windows 使用者已登入桌面、已配對並已允許本次控制。Mac 需有 cua-driver 和 ShareScreen 系統權限。執行時暫停手動操作。下列命令分開使用，SSH socket 可附加到 desktop.sh。Windows 以目前登入使用者的一般權限啟動一次性測試，沒有登入觸發器，最多兩分鐘。只傳送固定操作到指定程式，結束移除工作與遠端測試檔。

```sh
# 已從 Windows 連到 Mac，且控制視窗已開啟
bash scripts/dual/desktop.sh --windows "$WINDOWS_HOST"

# 切換 Windows 至接受控制。此操作會停止原反向控制。
bash scripts/dual/desktop.sh --windows "$WINDOWS_HOST" --receive

# Mac 已選好要連線的裝置和延伸目標
python3 scripts/dual/mac_workspace.py --resume
```

更新需另行確認可中斷共享，先在 Mac 中斷連線。使用 --update 取代 --receive，會自動更新 Windows、檢查已安裝程式 SHA-256、操作頁籤及開始共享。勿在不同裝置或未確認目標時啟用。實際桌面測試不等同於藍牙硬體、觸控板手感或肉眼畫質驗收。

### 工作區操作檢查

在已開啟的 Mac 工作區執行 `python3 -B scripts/dual/check_workspace.py`。依序打開四個設定頁、診斷總覽、除錯捷徑及網路介面，重新整理後回首頁。測試不更改偏好、不覆寫剪貼簿。Windows 的 `--inspect` 需要已啟用 Mac 延伸，會驗證滑桿、總覽數值欄、除錯捷徑及重新偵測入口。兩項檢查已加入串接驗收。兩端測試各自檢查頁面與操作，不驗證像素相等。

### 串接驗收

在兩台已配對且工作區可見、Mac 位於首頁且已選好 Latitude、Windows 已開始共享，兩台都已解鎖並已儲存工作時，設定 WINDOWS_HOST 與選用的 SSH_SOCKET，執行 `bash scripts/dual/accept.sh`。需要上述單次規則時指定 --temporary-rule。任一檢查失敗即停止。先核對已儲存的配對裝置指紋，再由 Mac 允許該裝置本次鍵鼠控制，Windows 以空白 IPv4 自動尋找。反向文字測試完成後會切回 Mac 主控、恢復原訂延伸目標，在 Windows 驗證兩個模式、排列、設定、診斷與首頁，最後執行正向收字並返回 Mac。傳輸與桌面驗證均使用正式 App 既有授權，不代替解鎖、首次配對或系統權限核准。自動驗收不含安裝更新。

已處於 Mac 延伸模式時，可單獨執行 `bash scripts/dual/desktop.sh --windows "$WINDOWS_HOST" --inspect` 和 `python3 scripts/dual/mac_workspace.py`，後者要求三次樣本皆有 Windows 畫面提交，沒有把 60 fps 設為通過門檻。

正向收字可獨立執行 `bash scripts/dual/desktop.sh --windows "$WINDOWS_HOST" --forward`。測試要求 Mac 允許發送測試事件，已啟用鍵鼠控制，配置中主螢幕尺寸唯一且只有一個左右相接的鄰居。固定從共同邊中點移動，檢查正式工作區的控制權與 Windows 測試框焦點，輸入 abc、左方向鍵、x，比對 abxc 並確認控制權返回。Windows 專用文字框停用自己的 IME，這項驗收不涵蓋 Windows 中文輸入法。測試期間請勿手動切換焦點。

### 微軟注音與 60 fps 驗收

在 Windows 選定繁體中文微軟注音（標準鍵盤），Mac 選 1080p 60 fps。使用
`SHARESCREEN_QA_IME=1 SHARESCREEN_QA_60=1 bash scripts/dual/accept.sh --temporary-rule`
執行含兩項檢查的全程測試。只在已同意臨時測試規則時使用該參數。請勿在測試中搶走焦點。
中文檢查使用獨立 Windows 編輯框，經由 Mac 送出注音實體鍵位，核對「中文」上屏並返回。
捲動檢查以 Mac 虛擬螢幕上的動態文字為負載，暖機後取 12 筆 Windows 提交呈現速率，平均至少 59 fps、每筆至少 57 fps。它無法量測面板掃描或每一幀間隔。

實體滑鼠另測。確認 Windows 裝置管理員的滑鼠上層為藍牙，反向連線後在 Mac 執行
`swift scripts/dual/Mouse.swift`。用該滑鼠在 Windows 控制區中央啟用、移動、點擊、上下捲動，再按 Esc。
測試視窗只驗證收到的事件種類，無法自動識別輸入裝置，需由操作人確認。滑鼠與鍵盤分開驗收。
