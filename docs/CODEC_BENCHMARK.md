# 2026-12-17 桌面捲動編碼比較

在 Apple M2 Pro 使用 FFmpeg VideoToolbox，禁止軟體回退，啟用 realtime、停用 B 幀。來源為 1920×2160 深色底的中英文字與程式碼，每幀垂直移動 6 px，截取 1920×1080，60 fps，YUV 4:2:0，FFV1 無損參考檔。180 幀雜湊均不同。以 ffprobe 核對幀型及串流平均位元率，將兩輸入時間基準設為 1/60 並依序號對齊，以 FFmpeg ssim 的 All 比較。

| 編碼 | GOP | 目標 Mbps | 實際 Mbps | SSIM |
|---|---:|---:|---:|---:|
| H.264 | 1 | 72 | 73.07 | 0.9586 |
| H.264 | 1 | 12 | 45.06 | 0.9278 |
| HEVC | 1 | 12 | 38.39 | 0.8639 |
| H.264 | 60 | 12 | 12.16 | 0.9982 |
| HEVC | 60 | 12 | 7.15 | 0.9985 |

GOP 60 的兩組均有 3 個 I 幀和 177 個 P 幀。三秒規律捲動有利於幀間預測。目標位元率不等於上限，SSIM 不衡量鍵鼠延遲或文字可讀性。此為獨立編碼測試，未走 App 的低延遲設定、網路與 Windows 解碼呈現。Latitude 的 Iris Xe 及 Microsoft.HEVCVideoExtension 已確認，還需以 Media Foundation 實際解碼。

## 0.14.10 的串流設計

兩端分享畫面須為同一發行版。StreamPrepare 與 StreamReady 要求 inter 欄位及相同的畫面規格。HEVC → H.264 → H.264 獨立幀為 Mac 自動模式的啟動順序。Windows 反向使用 H.264 1080p30，編碼器不可用時才使用 JPEG 1080p24。保留分離的雙向認證 TLS 影像連線。

相依幀要求首幀提供參數集和 IDR，序號從 1 開始且連續。Mac 在編碼前檢查容量，最多兩筆編碼工作、三筆已編碼排隊。接收端等待上一幀離開待解碼位置，最多等待 350 ms。只在獨立幀模式覆寫壓縮資料。Mac 每隔約一秒的編碼幀數強制同步。錯序、損壞及解碼失敗會終止影像串流，未實作線上 IDR 重送。重新啟動串流會重新建立參考鏈。

參考 [Apple 低延遲編碼](https://developer.apple.com/documentation/videotoolbox/kvtvideoencoderspecification_enablelowlatencyratecontrol)、[H.264 IDR 語意](https://www.rfc-editor.org/rfc/rfc6184.html#section-3)、[AV2 規格](https://av2.aomedia.org/)。

### Latitude 解碼器相容性

這台 Latitude 的 HEVC 解碼器不提供 ICodecAPI，但能透過 IMFAttributes 設定 [MF_LOW_LATENCY](https://learn.microsoft.com/en-us/windows/win32/medfound/mf-low-latency)。啟用後，12 幀連續輸入解碼至第 11 幀。Mac 因此在畫面停止變化時保留最後一幀，延後 65 ms 補送，以免最後一次點擊或輸入的結果滯留。這項測試無法推算螢幕顯示延遲。

同一組裝置與捲動測試，修正後 HEVC 首次成功，2332 ms 就緒。三次讀值如下。提交呈現不代表面板實際更新率。

| 1080p60 | Windows 提交呈現（fps） | 送出流量（Mbps） |
| --- | --- | --- |
| HEVC | 53、56、57 | 5.6、5.5、5.5 |
| H.264 低延遲 | 58.1、55.4、56 | 4.5、4.1、4.0 |

設定的位元率與編碼方式不同，且沒有同畫質對照。這組短樣本中 H.264 流量較低，無法判定 HEVC 在此裝置上更省頻寬。
