# M3 實作契約：Mac 延伸桌面 → Windows 指定顯示器

M2 加密配對與鍵鼠控制保留。使用 QueryDisplayConfig 辨識內建／外接與 friendly name；使用者先選定已確認為外接的 Windows 目標，不依賴 EnumDisplayMonitors 的順序猜測 Dell。

- Mac 動態檢查 CGVirtualDisplay classes；建立 1920×1080、非鏡像虛擬顯示器。不存在／建立失敗即明確拒絕，不修改實體顯示模式。
- ScreenCaptureKit 只擷取該 display；VideoToolbox 產生 H.264 Annex B。首版以 1080p30、每幀 IDR（含 SPS/PPS）換取可丟棄舊畫面的簡單低延遲路徑；1080p60／跨幀編碼待實測最佳化。
- 影像使用第二條 mutual TLS 1.3 連線（同一指定 port），以控制 session nonce、stream ID、隨機 grant 與完全相同 TLS peer fingerprint 綁定。不得用未配對的 HTTP／UDP 傳輸。
- Frame header 有固定大小與最多 6MiB body、讀寫期限、遞增 frame ID。影像單槽佇列可替換舊 IDR；不佔用控制／輸入佇列。沒有 frame、影像連線失效或解碼錯誤即關閉接收視窗，恢復 Windows。
- Windows Media Foundation H.264 decoder，NV12 → BGRA → GDI 全螢幕視窗，只覆蓋指定 monitor；不變更 Windows 原生螢幕配置。不全域 ClipCursor、不攔截 Windows 本機鍵鼠。
- 順序：prepare → receiver ready／video grant → capture/send → Windows 真正繪製首幀 → commit／ack → Mac 套用 Dell 的 Mac-native cursor binding。
- prepare 起就禁止將遠端 Windows 輸入送到被覆蓋的 monitor；Mac 僅將 Latitude input 送給 Windows，Dell input 由 Mac 本機虛擬顯示器處理。
- 停止／失敗／斷線／鎖定／睡眠先停止捕獲輸入、釋放鍵鼠，再關閉影像與虛擬螢幕；所有回覆帶 stream ID，舊回覆不得啟動新串流。
- 保留來源與 MIT attribution：VirtualDisplayKit commit 32227f2ccdbc982f8568dcee33ead2878a9698a6，只使用 private API declaration header；自寫生命週期與擷取，避免整合其 preview/UI。

驗證：模擬 receiver 與兩條真 TLS 連線，涵蓋首幀提交、錯誤 peer／grant／session、影像上限、重播、單槽替換、停止／斷線復原與 hidden monitor input 拒絕。Swift 編碼 framing 與 bindings 測試；Windows native decoder／視窗交叉編譯與實機驗收分開。未取得錄影／輔助使用權限不啟動擷取；不自動核准系統權限。

目前實作與測試紀錄見 VALIDATION.md；首輪原生畫面仍需硬體驗收。
