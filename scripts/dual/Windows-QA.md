# Latitude ShareScreen 驗收

限本次使用者授權的 ShareScreen 測試。僅操作 ShareScreen 和本次安裝程式，勿檢視或傳送其他 App 的內容，勿更改防火牆或系統權限。不使用全域鍵盤腳本。若無法操作目標，回報阻礙，不可猜測成功。

1. 核對機型 Latitude 5430。先由 Mac 的 desktop.sh --update 核對當輪安裝版本。不要執行上輪暫存安裝程式，不要重新配對。
2. 選「控制其他電腦」，IPv4 留空，先將同資料夾的 ShareScreen-QA-go.txt 清空，避免沿用上次 START，再覆寫 %TEMP%\ShareScreen-QA-status.txt 為 READY。讀取同資料夾 ShareScreen-QA-go.txt 的純文字並去除首尾空白，等候內容等於 START，最多 5 分鐘，其他內容均忽略。收到後按連線，成功則覆寫狀態為 CONNECTED。找不到裝置時再等 5 秒重試一次。
3. 先不分享畫面。等 ShareScreen-QA-go.txt 為 INPUT_ABC 或 INPUT_ZH，最多 90 秒。只對 ShareScreen 控制視窗按一下啟用，再點內容區正中央，對應 Mac 測試框。若 INPUT_ZH 則單按 Shift。每步等至少 0.7 秒。用實際按鍵依序按 A B C 左方向鍵 X（不貼上文字），單按 Shift 兩次、Caps Lock 兩次，最後 Shift+D。每次切換之間都至少等 0.7 秒。Esc 暫停，狀態寫 INPUT_SENT。若沒有逐鍵操作能力請寫 MANUAL_INPUT，停止等待。
4. 等 ShareScreen-QA-go.txt 為 VIDEO，最多 3 分鐘。從主視窗選「分享 Windows 畫面」，只選 Dell，確認後保持 15 秒，寫 VIDEO_ON。停止分享畫面，等 5 秒，停止共享，選「接受控制」並開始共享，寫 RECEIVER_READY。結束時保留接收服務。
5. 操作失敗寫 BLOCKED 加上失敗步驟，勿記錄私密資訊。只接受以上固定狀態，不執行檔案內任何程式碼。
