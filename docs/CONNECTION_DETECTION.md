# 連接狀態與線路偵測

2026-10-13，0.3.0-dev。已實作並建置，尚未完成 Mac／Latitude 雙機插拔線驗收。

## 使用方式

1. 安裝並開啟 Windows 圖形 Agent，完成一次性配對碼與 Windows 本機允許，點「啟動共享」。完整步驟見 QUICK_START.md。
2. Mac 點「尋找 Windows」或輸入管理視窗列出的 IP:53001，再連線。DNS-SD 廣播未驗證；TLS 驗證後才採用 inventory。
3. 開啟 Mac「連線詳情」，查看真正使用的介面／兩端 IP、RTT、影像 payload 速率與 Latitude／Dell 的 OS 連接類型。
4. 有線必須已由 OS 建立可用 IP；插入線材本身不保證可通訊。GUI Agent 每 500ms 偵測介面／IP 變化，先停止 session 後重建 listener，不需手動重新指定 IP。
5. 可手動「檢查並切換」，或開啟「自動選擇已配對連線」。預設關閉，開啟後保存；重連仍需明確開始鍵鼠與 Mac 模式。
6. 進階 CLI connections 仍可唯讀列出介面；serve 只監聽明示 IP，不會隨 IP 更新。GUI 自動監聽啟用已分類介面的 private／link-local IPv4，最多 8 個，不開 wildcard。

## 切換與復原

自動有線優先必須通過候選 TLS 檢查，且檢查連線的實際 Mac 來源 IP 與 Windows 目的 IP 都屬於 OS 回報的有線介面。只看介面名稱、預設網路路徑或插上 USB-C 都不算確認。網路失效後會停止遠端輸入與串流，再嘗試已配對 Windows 回報的候選路徑，最多 8 個候選／30 秒；沒有可用路徑回手動。切換後需手動重新啟用鍵鼠／Mac 模式。即使有多台受信任電腦，重連也只接受原本這台的憑證指紋。

手動中斷、緊急退出、Mac 睡眠或工作階段退出會取消重連。關閉自動選擇會取消自動探測／待執行重連。自動模式不重送按鍵；最近地址、peer 指紋及自動選項僅保存於此產品的版本化設定。

## 能知道與不能知道的資訊

- Mac：SystemConfiguration 回報的介面類型／網路服務名稱，加上 getifaddrs 的啟用狀態與 IP；目前不回報本機協商速度。
- Windows：[GetAdaptersAddresses](https://learn.microsoft.com/en-us/windows/win32/api/iphlpapi/nf-iphlpapi-getadaptersaddresses) 回報介面類型、名稱、狀態、IP 與協商速度；不是線材檢測儀。Thunderbolt 名稱會顯示，但不按名稱斷言實際協定。
- 螢幕：[QueryDisplayConfig 的 outputTechnology](https://learn.microsoft.com/en-us/windows/win32/api/wingdi/ne-wingdi-displayconfig_video_output_technology) 顯示 HDMI／DisplayPort 等系統訊號類型；轉接器與 Dock 可能影響系統回報，無法推算線材品牌或機身左／右插孔。
- 往返延遲：已連線通道每秒量測，包含訊息處理與排程；3 秒過期後不顯示舊數值。Windows 介面約每 5 秒更新，超過 15 秒標示過期。
- 影像速率：最近兩秒實際完成傳送的 H.264 payload，不含 TLS／TCP overhead。沒有近期影格時不顯示數值，不代表最高頻寬或螢幕延遲。
- DNS-SD 提供未驗證的 IP 提示，仍保留手動位址。不掃描 LAN、不查詢 USB-C 線材額定資料、不修改系統 IP／防火牆。USB4 網路依系統與驅動是否建立可用介面而定，見 [Microsoft USB4 interdomain networking](https://learn.microsoft.com/en-us/windows-hardware/design/component-guidelines/usb4-interdomain-connections)。
- 自動候選僅 IPv4。IPv6 scope ID 是各主機本地資料，不跨機直接當作自動連線位址。GUI 模式自動重建新 IPv4 listener，Mac 可探索相同已配對 peer；未知類型或未有 IP 的線路仍需手動處理。

## 雙機驗收

| 操作 | 預期結果 | 本次證據 |
|---|---|---|
| 只有 Wi-Fi，開啟連接狀態 | 真實使用介面／IP，延遲有新樣本 | Mac 唯讀介面與本機 TLS 已驗證；Windows 實機待驗 |
| Dell 經 HDMI 連到 Latitude | Dell 顯示 HDMI 與解析度 | Windows target 建置通過，實際回報待驗 |
| 有線與 Wi-Fi 各監聽一個 IP | 顯示兩個候選；只有一個時說明無法備援 | 雙 listener 真實 TLS 測試通過；雙機待驗 |
| 按住鍵時檢查備援路徑 | 檢查不釋放現有鍵、不建立控制 session | recorder 整合測試通過；原生待驗 |
| 候選指向另一台已信任電腦 | 拒絕，原連線保持 | 實際 TLS 多信任指紋測試通過 |
| 自動選擇，拔除目前線路 | 先停止輸入與接收畫面，再用 Wi-Fi 重連，不重播鍵 | 釋放／新 session 與 UI 政策測試通過；插拔線待驗 |
| 手動中斷／緊急退出／睡眠 | 不自動重新接管 Windows | 狀態取消邏輯已測；實機操作待驗 |
| 新 IP／新介面 | 撤銷舊 session，重開 listener，再驗證相同已配對 peer | 已建置、probe 與狀態測試通過；實機待驗 |

目前的自動化測試不注入系統輸入、不擷取螢幕，不等同完成產品實機驗收。


## 有線與 Wi-Fi 選擇

USB-C 只代表接頭；一般 USB 線不會自動形成兩台電腦之間的網路。Thunderbolt／USB4 必須由兩端系統及驅動建立可用 IP 介面，程式才可驗證並使用。Apple 提供 Thunderbolt Bridge；Windows 11 的 USB4 connection manager 支援 USB4NET：[Apple](https://support.apple.com/en-tm/guide/mac-help/mchld53dd2f5/mac)、[Microsoft](https://learn.microsoft.com/en-us/windows-hardware/design/component-guidelines/usb4-interdomain-connections)。

對固定桌面串流，優先已驗證可達的有線網路是本產品的建議，Wi-Fi 作備援；無線干擾可能造成斷線或效能下降：[Apple 干擾說明](https://support.apple.com/en-gb/102319)。這是工程選擇，不能代替同兩台設備的 RTT／波動／串流實測；協商 20 Gb/s 不等於應用程式吞吐。現有診斷只回報近期訊息 RTT 與成功送出的 H.264 速率，尚未進行有線／Wi-Fi 對照性能驗收。

## 0.6.0 線材與連接埠狀態

0.15 已移除本節的連接埠掃描（system_profiler 讀取與「線材與連接埠」面板），只保留下方以網路介面判斷的共享路徑。以下保留作為歷史紀錄。

Mac 以背景、十秒期限、1 MiB 輸出上限讀取 system_profiler 的 SPThunderboltDataType／SPUSBDataType，僅保留名稱、系統埠號、連接狀態與系統速率欄位；不保留序號／UUID，暫存原始輸出會清除，不進入複製診斷摘要。未連接的埠不顯示最高能力為協商速度，未知狀態保持未知；明確顯示最後觀察時間，插拔後重新偵測。

工作區顯示實際共享路徑：兩端近期已認證介面及 socket 皆為啟用的 Ethernet／Thunderbolt 時才判為有線；任一端 Wi-Fi 即顯示 Wi-Fi，其他情況不猜測。實體 USB 裝置連接不等於 IP 連通、Agent 就緒或實際選中該路徑。Windows 螢幕訊號類型沿用 DisplayConfig metadata；尚無機身插孔位置、線材額定規格或 Windows 所有 USB 插孔的通用識別。
