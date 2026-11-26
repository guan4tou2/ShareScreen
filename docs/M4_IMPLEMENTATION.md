# M4：日常操作與故障保護

2026-10-13，0.3.0-dev。程式與開發交付包已實作；原生操作與雙機驗收需依 HARDWARE_ACCEPTANCE.md 執行。此文件描述最終設計，不把交叉編譯當成 Windows 實測。

## Windows 圖形介面與安裝

Windows 使用 Rust 管理狀態、原生 Win32 視窗及通知區圖示。選擇原生介面是為了沿用既有接收器與系統 API，避免再加入 WebView／Tauri 的啟動及散布依賴。配對、公開憑證匯出／匯入、核對指紋、撤銷、啟停、狀態與登入後啟動都能在視窗內完成；關閉視窗收至通知區，「離開」才停止並退出。

ShareScreenSetup-Windows-x64.exe 內含公開程式 payload，安裝至目前使用者的 %LOCALAPPDATA%\Programs\ShareScreen，建立開始功能表及 Windows 解除安裝入口。沒有背景下載、系統管理員提權或自動修改防火牆。GUI 的登入後啟動選項只改目前使用者 HKCU Run；預設關閉。

安裝先寫入同層 staging，檢查 owned manifest、路徑與 reparse point，備份原版本後交換目錄。註冊失敗會恢復原程式檔案；新增或部分更新的系統註冊可能需再次安裝／解除安裝處理。禁止覆蓋沒有產品 manifest 的資料夾。更新保留額外使用者檔案，解除安裝只移除 manifest 所列產品檔案，保留額外檔案與另一個目錄內的配對資料。程式或輸入保護程序仍運作時禁止更新／移除。

Uninstall.exe 在安裝目錄內執行時，先複製到暫存 helper，等待原程序退出再移除 owned payload；暫存 helper 本身留在 Windows 暫存目錄供系統清理。沒有依照外部傳入任意目錄遞迴刪除。

## 獨立輸入保護程序

```mermaid
flowchart LR
  Manager[Windows 管理視窗] --> Worker[網路／影像程序]
  Worker -->|有界匿名 pipe / 序號 / 500ms Pulse| Guardian[獨立輸入保護程序]
  Guardian -->|唯一注入者| Input[SendInput / 已按住集合]
  Guardian -->|失聯或父程序退出| Cleanup[撤銷並持續重試 key-up]
  Manager -->|失去回應時終止 Worker| Worker
```

網路程序不直接注入鍵鼠；所有命令都由同一 EXE 的獨立子程序執行。Guardian 驗證實際父 PID、建立時間與 EXE 路徑，持有單例 mutex，匿名 stdin/stdout pipe 不對區網開放。JSON 每筆最多 4096 bytes，序號嚴格單調，回覆 deadline 2 秒。

500ms Pulse 續租；3 秒失去父程序心跳、pipe EOF、父程序退出或不合法序號會永久撤銷該 channel。先嘗試釋放成功注入的按住集合，再終止仍存活的網路父程序，確保接收視窗退出。若 Windows 鎖定／UIPI 阻止釋放，每 250ms 重試，直到集合清空才退出與放掉 singleton。新的輸入程序不得在舊集合尚未清除時接管。Lease 撤銷後任何遲到 Pulse 不能恢復控制。

Manager 每 250ms 檢查 worker；stdout 狀態超過 6 秒未更新或正常停止超過 5 秒，終止 worker。Guardian 不依賴 Manager 或網路程序的清理函式。若連 Guardian 本身也被強制終止、整個 OS 崩潰或永久阻止注入，仍需本機接管；這不是 kernel driver。

自動化測試以實際獨立子程序讓父程序突然退出，檢查 guardian 留存並重試失敗的釋放，使用 recorder 而非實體 SendInput。Windows 鎖定／解鎖的原生效果仍需實測。

## 網路更新與探索

GUI 啟動共享後，worker 每 500ms 重新偵測 OS 介面與螢幕。自動 listener 只綁定啟用 Wi-Fi／Ethernet／Thunderbolt 的私人或 link-local IPv4，最多 8 個，固定 TCP 53001；不開 wildcard。IP 或完整 monitor inventory 改變時先撤銷 session、關閉接收器與釋放，再重新開放實際可用位址。沒有網路／顯示器或 Windows 未解鎖時顯示等待原因。

Windows 在已開放 listener 的介面發布 _sharescreen._tcp.local DNS-SD（UDP 5353），包含 full public fingerprint、協定版本、port 與 IPv4；TTL 120 秒、每 10 秒公告，停止時送 goodbye。Mac「尋找 Windows」用 NetServiceBrowser／NetService 解析。每次最多 16 services、8 位址，拒絕無效 TXT 與 IPv4 sockaddr。不枚舉網段或掃描 TCP port。

廣播只是未驗證提示，不建立信任。首次仍需交換公開 PEM 並核對雙端指紋。已配對後的自動復原先用獨立 mutual TLS 的 discovery probe；probe pin 集合縮至 expected leaf，不發 Hello、不建立控制權、不注入或釋放現有輸入，回報已驗證 inventory。另一台受信任電腦或未配對指紋不能取代原 Windows。

自動選擇預設關閉，由 Mac 使用者明確開啟並保存在專案設定。恢復已儲存選項時可探索已配對 Windows；成功連線仍需明確啟用鍵鼠與 Mac 模式。手動中斷、緊急停止、睡眠取消目前探索／重連；再次連線或明確尋找才重新開始。保留手動 IP 操作，探索被本機網路權限或防火牆阻擋時可使用。

## 螢幕身分與排列

Windows 原生 QueryDisplayConfig 的 monitorDevicePath 用於讀取對應 EDID。通過 header／checksum 且數值序號非零時使用 manufacturer、product、serial 作為 stable_id；否則使用 device path hash，後者只保證同一連接位置的識別，不能承諾跨 Dock／插孔保持。相同 stable_id 出現多次時清除該 binding，避免兩個無法分辨的顯示器共用位置。

輸入協定仍用本次 GDI monitor ID；Mac 保存 stable_id → GDI ID 的 mapping，在新 inventory 重新綁定到舊邏輯位置。新的實體螢幕不繼承被重用 GDI ID 的其他螢幕位置。Dell 接收器選擇亦保存 stable_id；只有唯一匹配且符合外接 1080p 條件時才復原選項。重新偵測後仍由使用者載入、確認與套用排列，不自動開始控制。

## 交付邊界

已提供 Mac .app、Windows 圖形 Agent／portable ZIP、獨立 .exe 安裝程式與可重現建置。Mac 為 ad-hoc 簽署，Windows 尚無 Authenticode；正式簽章／公證需要持有者的 Apple Developer ID 與 Windows code-signing 憑證。沒有以繞過系統警告取代簽章。

本機測試、原生編譯、PE 依賴與包完整性是 build-verified；Mac GUI 被鎖定工作階段阻擋，Latitude 無可操作連線，所以安裝／解除安裝、DPAPI、原生鍵鼠、H.264、HDMI 回報與雙機插拔仍是 hardware-verification pending。具體清單集中在 HARDWARE_ACCEPTANCE.md，不再列為尚未寫的程式功能。
