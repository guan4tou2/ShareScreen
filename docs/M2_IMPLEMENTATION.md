# M2：Windows 控制模式實作契約

本輪完成安全連線、Windows Agent、Mac 輸入與 UI 接線；串流維持 M3。先支援一台 Mac 對一台 Windows。使用者已確認 Latitude 為 Windows 11 Pro 25H2，兩台在同一個 Wi-Fi；第一輪先以該區網驗收。

## 操作流程

1. Windows Agent 首次執行建立本機 TLS 身分，顯示可匯出的公開憑證與 SHA-256 指紋。
2. Mac 亦建立本機身分。使用者將各端的公開憑證提供給對端，並核對指紋確認信任；私鑰不能匯出。
3. Windows 明確啟動控制 listener；只有指定信任憑證能建立 mutual TLS 1.3 session。Mac 指定 Windows IP 與 port 連線。
4. 連線回傳 Windows 真實螢幕資訊，Mac 用於可拖曳排列。沒有 Windows inventory 時只提供示範預覽，禁止注入。
5. Mac 點「開始控制」且輔助使用權限已授予後，游標跨入遠端方塊才攔截鍵鼠，事件 tap callback 禁止阻塞網路。
6. Ctrl+Option+Escape 或 Mac 停止按鈕釋放遠端並恢复本機。斷線／事件 tap 停用／錯誤同樣復原。Windows Ctrl+C 或停止亦釋放輸入。

## 安全與失效要求

- TLS 1.3 mutual authentication，雙端信任固定 peer certificate；不能危險接受任意憑證或忽略握手簽章。
- 本機密钥 Mac Keychain / Windows DPAPI；公開憑證與 trust 可存設定檔。不得輸出秘密。
- 本輪採手動核對公開憑證配對，使用者明確完成双方信任。未完成者不開放輸入。
- 16KiB 控制訊息上限；握手、frame 讀取都有 deadline；阻塞／半包／慢連線不可凍結 watchdog。
- session nonce、單調序號；活躍 session 才允許輸入。Windows 對指定 monitor 的本地像素範圍驗證，絕不能允許任意 desktop 注入。
- heartbeat 每秒，3 秒未收到 peer 心跳撤租並關閉連線；斷線、drop、停止先 release all。
- Mac callback 只用 bounded try_send；滿載立即停止控制而非丟棄 key-up。
- 遠端滑鼠移動與键碼接收 Windows virtual-key，Mac 以明確映射轉譯；不支援按鍵回本機／提示，不能用 Mac code 原值當 Win VK。
- 螢幕 sleep、Lock／UAC／Secure Input 限制明示；本輪不承諾提權視窗。

## 分工與 C ABI

OpenCode 修改 session crate、Windows runtime、Cargo 依賴與 transport 測試；主代理修改 SwiftUI／Mac 輸入模組及文件。不要同时改相同文件。

session crate 需提供 staticlib C ABI：`ss_session_init_identity(directory)`、`ss_session_trust(directory, peer_cert_path, expected_sha256)`、`ss_session_connect(directory, address)`、`ss_session_status(handle)`、`ss_session_send(handle, input_json)`、`ss_session_stop(handle)`、`ss_session_free(handle)`、`ss_session_string_free(pointer)`。API 签名及返回 JSON 须在 header 記錄，handle 安全設計；send 非阻塞且隊列滿載／未驗證／断线返回錯誤。

status: `{"state":"connecting|connected|disconnected|error","error":null,"peer_fingerprint":"...","monitors":[{"id":"...","name":"...","x":0,"y":0,"width":1920,"height":1080,"scale":100}]}`。

input JSON: `{"kind":"move","monitor":"...","x":10,"y":20}`、`{"kind":"button","button":"left|right","down":true}`、`{"kind":"key","vk":65,"down":true}`、`{"kind":"scroll","horizontal":false,"delta":120}`、`{"kind":"release_all"}`。key/button/scroll 只能在先有合法 monitor move 選取 remote target 後接收。

init identity／trust 回 `{"ok":true,"fingerprint":"...","certificate_path":"..."}` 或 `{"ok":false,"error":"..."}`。未知 handle／空 pointer 必須有明確安全規範。private key 與公開憑證對應必須驗證，trust 寫入原子且可撤銷。

## 驗證

以本機兩組真身分建立 TLS loopback integration（注入 backend 用 recorder，不能實際操控系統）；涵蓋正常握手和輸入、未知 peer／指紋錯誤拒絕、過長／半包超時、兩端斷線釋放、隊列滿載、heartbeat、越界 monitor 事件及序號重播。

Windows 專用 main 與 DPAPI 需實際 cross-check。Mac Swift session C ABI 與輸入擷取需 build/test。實機缺少時保留可執行步驟與 artifact，不宣稱雙機硬體通過。
