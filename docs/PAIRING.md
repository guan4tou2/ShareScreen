# 0.4 配對碼

一般流程為 Windows 顯示六位碼 → Mac 尋找 Windows 並輸入 → Windows 允許此 Mac。憑證交換自動完成；配對一次後持續使用既有 mutual TLS 1.3、Keychain／DPAPI 和撤銷。舊的 0.3 配對資料保留。兩端都需更新至 0.4 才能使用新配對入口。

## 生命週期與限制

- Windows 本機按下顯示配對碼才開啟 TCP 53002。120 秒、最多五次 accepted connections（包含錯誤／慢速請求），各 listener 共用額度；正常共享仍使用 53001。
- 只綁啟用且由 OS 辨識的 Wi-Fi／Ethernet／Thunderbolt 私人或 link-local IPv4，最多八個；不綁 wildcard、不掃描 LAN、不自動改 IP／防火牆。測試允許 loopback ephemeral port。
- 一次只有一個 pending request。待核准時 Mac 斷線亦會關閉配對；逾時、取消、拒絕、成功後清掉配對碼與 request token，必須重新產生才可再配對。
- Windows 批准的是畫面目前顯示的確切 token；舊 token 不可核准新請求。裝置名稱經清理，只是已驗證連線的顯示名稱，來源 IP 同時顯示。
- Mac 關閉／中斷／睡眠會取消未完成配對，清空輸入碼。背景 worker 有總期限，所有 frame 最多 8192 bytes；header/body/write 與 TLS 都有期限。

## 驗證順序

1. 系統 RNG 產生六位碼與每次嘗試的 32-byte nonce；碼不寫設定、日誌或探索廣播。
2. RustCrypto spake2 0.4.0 的非對稱 Ed25519Group SPAKE2：Mac A、Windows B；角色字串包含 ShareScreen 配對版本及本次 nonce。不直接傳送配對碼，也不用它直接作 AES 金鑰。
3. PAKE 輸出經 HKDF-SHA256，salt 是版本、nonce、B/A 訊息的 SHA-256。兩個方向使用不同 label 導出 AES-256-GCM 金鑰。各金鑰只使用一次 nonce 0，AAD 綁定相同 transcript；每次 PAKE 都重新產生秘密。只交換公開 DER 與清理後名稱。
4. 立即在同一 TCP stream 使用原有 pinned mutual TLS 1.3。雙端 verifier 只釘選剛由 PAKE 驗證的葉憑證，CertificateVerify 仍由 rustls/ring 驗證；沒有 accept-any verifier，也沒有透過未知憑證開放一般控制。
5. TLS 完成後 Windows 才顯示 pending request。本機允許前兩端 trust store 均未新增；配對 listener 沒有 input/video backend，不建立控制租約。
6. Windows 允許後 Mac 保存 Windows pin、送 commit；Windows 確認活躍 TLS client 的 commit 後保存 Mac pin、送 complete。未完成時只回滾新加入的 pin，已存在的配對不移除。一般 session 再從原 trust store 載入，不接受廣播指紋代替配對。

此流程沒有聲稱分散式儲存的跨主機原子交易：若 Windows 最終回覆已送出但 Mac 在收到前突然斷電，可能留下已核准的單邊釘選。它仍只指向已驗證與本機允許的裝置，無輸入租約；可重新用新碼完成或撤銷。硬性終止程序／磁碟故障同樣不能保證跨主機 rollback。

## 密碼學相依與開發版界線

使用 [RustCrypto SPAKE2 文件](https://docs.rs/spake2/0.4.0/spake2/) 的 PAKE 性質與明確角色設計。實作版本固定於 lockfile；該套件文件明示未經獨立第三方安全稽核及 timing 限制。此發行仍為開發版，不能宣稱協定已完成獨立安全稽核；先以短期隨機碼、五次額度、本機允許及原有 TLS 私鑰證明限制風險。SPAKE2 參考 [RFC 9382](https://www.rfc-editor.org/rfc/rfc9382.html)，不宣稱此 Ed25519Group 實作與 RFC P-256 ciphersuite wire-compatible。

## 驗證

真 TCP + PAKE + mutual TLS 測試涵蓋正常雙端 commit 後一般控制握手、核准前無 pin、stale request、wrong code／額度、拒絕、逾時、取消、Mac 斷線、私鑰不符與 Windows 儲存失敗／保留既有 Mac pin。密文改寫、方向對調、跨 transcript 重播亦有測試。測試使用記憶體 secret store 與 recorder，不擷取螢幕或注入系統輸入。

Swift 驗證 IPv4／專用配對 port、拒絕非區網目標與無效碼、探索有線 link-local 優先且不變更信任。Windows GUI 本機按允許、真正 DPAPI／Keychain 與雙機首次配對仍需更新兩端後實測；歷史 0.3 手動配對與有線 TLS 已測通，不能代替 0.4 新流程實測。
