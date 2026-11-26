# 安裝與首次使用，0.6.6

Mac 開啟 `ShareScreen-Mac.dmg`，把 App 拖到「應用程式」，從固定位置啟動。映像與 App「設定 → 安裝與版本」都附 Windows 安裝檔，可經 USB 隨身碟複製至 Windows 電腦。Windows 安裝精靈區分首次安裝、更新與 `--uninstall`；背景安裝完成後提供「開啟 ShareScreen」，不必另找開始功能表。

安裝僅對目前使用者生效。更新先要求從通知區離開舊程式，不強制終止使用者的程序；檔案與註冊仍使用原有 transaction／rollback，保留身分與排列。安裝中不允許正常關閉，錯誤保留在畫面，可修正原因後重試；不顯示推測的進度百分比。移除程式需明確確認，配對資料與額外檔案保留。

首次使用由 Mac 工作區的「下一步」帶領：Windows 顯示六位配對碼 → Mac 選擇電腦並輸入 → Windows 允許 → 啟動共享 → Mac 連線 → 確認並套用實際排列 → 鍵鼠權限 → 開始控制。已配對裝置直接連線；位址異動可重新尋找已記住的 Windows。畫面擷取權限僅是 Mac 延伸模式的前置需求，不阻止基本鍵鼠共享。

權限狀態使用實際的 AX／ScreenCapture preflight，每兩秒與回到 App 時更新。設定按鈕只開啟對應 OS 頁面，使用者自行授權；「複製目前程式位置」減少手動輸入，未改 TCC、Keychain ACL 或系統安全保護。單一已確認外接螢幕可自動選作候選，未知／內建面板不自動選取，但使用者可明確選擇，Mac 延伸仍需明確啟用。

Mac 工作區與設定分頁；常用控制／模式／權限在工作區，連線位址、IME、安裝檔、手動憑證在設定。Windows 工作區、配對、連線詳情分頁，完整指紋與 PEM 只在進階配對；啟停按鈕依信任與真正 worker 存活／停止狀態決定。配對完成不會自動開始控制。

## 開發版簽章界線

目前未提供正式發行憑證。預設 Mac ad-hoc、Windows 未正式簽章；`.dmg` 封裝本身不代表已公證。固定安裝路徑不能消除 code requirement 隨 ad-hoc 更新而變的問題，更新後仍可能需要重新授權。

`scripts/make_app.sh` 支援 `SHARESCREEN_MAC_SIGN_IDENTITY` 指定已存在的簽章身分；指定時加入 hardened runtime 與 timestamp，未指定時維持 ad-hoc。不自行建立憑證、不修改授權、不宣稱已公證。正式發行還需合適的 Developer ID、Apple 公證與 Windows 發行簽章。參考 [Apple code signing requirements](https://developer.apple.com/documentation/technotes/tn3127-inside-code-signing-requirements/)。

開發者可執行 `bash scripts/build_all.sh`，依序跑環境／程式／畫面比例檢查、Windows 安裝包、Mac App（包含同版 Windows 安裝檔）、DMG 及成品一致性核對。版本取自根目錄 `VERSION`，Windows payload 隨附 `VERSION.txt`；App、DMG、ZIP 與 installer 內嵌檔案逐一比對。成功產生 `dist/verification.json`，`dist/build-status.json` 標示 complete。失敗會標示階段並移除舊驗證紀錄；既有檔案不能代表本次成功。並行執行會拒絕；若程序被強制中斷留下 `dist/.build-all-lock`，先確認原建置已停止，再移除鎖目錄後重跑。此流程不安裝、啟動或授權程式。簽章驗證與磁碟映像 verify 通過只代表 build-verified；Windows 新 UI、安裝錯誤／完成／移除與新版本原生控制仍需各自實測。

排列支援實際 Mac 與 Windows 螢幕，合計最多 8 個；Windows 筆電／桌機與螢幕型號不限。拖動有磁性預覽，放開自動接到合法邊緣；螢幕名稱可修改、套用保存、取消還原。同版 Windows Agent 必須更新才能使用多螢幕與非 1080p 接收目標。

0.5.8 更新僅需 Mac，既有 Windows 0.5.7 與配對可沿用。Mac「設定」新增分開保存的游標／捲動速度；排列頁新增小縫隙提示與「貼齊此邊」，修改後仍需按「套用」。開發版簽章若使系統實際權限檢查未通過，需由使用者重新認可目前 App；不清除身分或配對。

## 0.6.0 更新與權限檢查

設定頁會顯示是否在 /Applications/ShareScreen.app 或 ~/Applications/ShareScreen.app 執行，提供顯示目前 App、開啟應用程式資料夾、檢查更新後權限，以及另存 Windows 安裝檔的入口。位置檢查不代表穩定簽章；Mac 系統授權仍須由使用者完成。Windows 的加密 Hello 現在使用根 VERSION，已連線端顯示版本及實際功能相容性；舊端版本未知不會被強制更新。

正式更新請以同一合法發行憑證設定 SHARESCREEN_MAC_SIGN_IDENTITY，並用 SHARESCREEN_REQUIRE_STABLE_SIGNATURE=1 執行 build_all；缺少 identity 時在封裝前失敗。預設仍為明確標示的 ad-hoc 開發包，尚無發行憑證／公證，不保證免除重新授權。避免搬移身分、清除 Keychain 或重建配對來處理更新。Windows 0.6.0 包含服務端握手並行與監控修正，實際更新可待電腦在身邊時完成。

0.6.1 的桌面切換、游標交接、觸控板送出節奏與探索選路修正僅需更新 Mac。現有正常使用的 Windows 與配對可保留。開發簽章更新仍可能需要由使用者重新認可 Mac 控制／擷取權限。

0.6.2 返程交接與 Mac 效能修正只需更新 Mac，原 Windows 版本與配對可保留。開發簽章更新後，以工作區的實際權限檢查為準；尚未通過才重新認可。

0.6.3 的管理視窗前景與 Mac 延伸游標速度修正只需更新 Mac，Windows 與配對保留。開發簽章以實際權限檢查為準；未通過才由使用者重新認可鍵鼠控制／螢幕擷取。

0.6.4 只更新 Mac 的游標定位回饋處理；原 Windows 與配對、排列保留。開發簽章若未通過實際檢查，才由使用者重新認可目前 App 的鍵鼠／擷取權限。

0.6.5 的方向鍵修正需要更新 Windows：先停止共享並從通知區離開舊程式，再執行新版安裝程式，重開後啟動共享。Mac 同版保留尚待實機驗收的定位回饋修正。配對與排列保留；開發簽章是否需重新認可，以 Mac 實際權限檢查為準。

0.6.6 只更新 Mac，Windows0.6.5保留。此版撤回不穩定的 Mac 延伸獨立加速與定位補償，使用 macOS 原生游標，交接舊位置過濾涵蓋兩個 Mac 畫面。配對與排列不變；開發簽章的權限依實際檢查，尚未通過才由使用者重新認可。
