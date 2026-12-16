# ShareScreen 發版與更新

[查看 GitHub Actions](https://github.com/guan4tou2/ShareScreen/actions/workflows/ci.yml) · [下載已發布版本](https://github.com/guan4tou2/ShareScreen/releases)

## 更新兩台電腦

1. 在 Mac 選單列或 Windows「設定」按「檢查更新」。私人 repo 需要有讀取權的 GitHub 帳號。已安裝 GitHub CLI 並登入的電腦會比較最近 100 筆 Release。Mac 支援 Homebrew 的預設安裝路徑，Windows 支援 GitHub CLI 預設安裝路徑。無 CLI 時選「查看下載頁」並在瀏覽器登入。
2. 同一個 Release 上，Mac Apple Silicon 下載 ShareScreen-Mac.dmg，Windows x64 下載 ShareScreenSetup-Windows-x64.exe。正式版只提示更新的正式版，開發版也會比對預發行版。略過草稿、非標準版本和缺少任一安裝檔的版本。
3. 將檔案雜湊與 Release 內的 SHA-256 核對。Mac 使用 `shasum -a 256 ShareScreen-Mac.dmg`，Windows PowerShell 使用 `Get-FileHash .\ShareScreenSetup-Windows-x64.exe`。
4. 游標回到本機，停止延伸與共享，從通知區和選單列結束程式。依[安裝說明](INSTALLATION.md)更新兩端。更新檢查不會自行中斷工作階段、下載或執行安裝檔。開發版可能需要重新認可權限。
5. 需要回退時，在 Releases 選擇上一版並下載同版的兩份檔案，依上面步驟停止後重裝。保留原配對資料，若有版本專屬的資料遷移，先閱讀該版本說明。

## 建置與發版

- 推送分支、發出 PR 或手動選 build 會檢查版本、執行 Rust 與 Swift 測試、原生幾何測試及封裝測試。Windows MSVC 先打包，macOS 再把同一份 EXE 放入 App 與 DMG，掛載後核對檔案、版本、授權及簽章。Actions 的 installers 成品保留 30 天，Release 獨立保存。
- 變更版本時同步修改根目錄 VERSION、Cargo.toml 的 workspace.package.version、Cargo.lock 的工作區套件與 CHANGELOG.md 的同版二級標題。執行 `python3 scripts/release.py prepare` 及 `python3 scripts/test_release.py`。每次發布使用新版本，禁止覆蓋同名 Release。
- 預發行可從 main 執行 Run workflow 選 preview，或在 main 最後一筆提交訊息加入 `[preview]`，也可推送與 VERSION 一致的開發版標籤，例如 `v0.14.3-dev`。擇一即可。GitHub 會先建立草稿、核對四份資產的 SHA-256，再發布並重新核對版本提交。測試版使用 Mac ad-hoc 簽章，沒有公證，Windows 測試版未簽章。
- 正式版需先完成[雙機驗收](HARDWARE_ACCEPTANCE.md)。在同一 main 提交執行 Run workflow 選 stable，approved_tag 輸入完整正式版標籤，例如 `v0.14.3`。這次手動觸發即代表操作者已核准，沒有另設第二人覆核。流程會確認同一提交已有已發布的預發行版、重跑測試、重建正式版本並簽章。若 main 已前進，需由新提交重新發預發行版並驗收。
- 只有 publish 工作有 contents 寫入權。遇到包裝失敗先查 Actions 的失敗步驟。遇到草稿殘留先核對預期提交及資產，不應略過核驗直接發布。若同版本已發布，改用下一版。

## 正式簽章

在私人 repo 的 Settings → Secrets and variables → Actions 設定下列 Secrets。將可存取 repo 和修改 workflow 的權限限於可信任的維護者。不要將憑證、密碼或私鑰寫進 Git 或 Release。

| 名稱 | 內容 |
|---|---|
| MAC_P12_BASE64、MAC_P12_PASSWORD | Developer ID Application 的 PKCS#12 檔案 Base64 及密碼 |
| APPLE_API_KEY_BASE64、APPLE_KEY_ID、APPLE_ISSUER_ID | 可送交公證的 App Store Connect 團隊金鑰 p8 Base64、Key ID 與 Issuer ID |
| WINDOWS_PFX_BASE64、WINDOWS_PFX_PASSWORD | 允許匯出的程式碼簽署憑證 PFX Base64 及密碼 |

Windows 先簽 Agent 再簽 EXE，兩者都檢查簽署者及時間戳。硬體金鑰或雲端簽章服務需另接供應商工具。Mac 使用暫存鑰匙圈及 hardened runtime 簽 App，再簽 DMG、送公證、附加票證並驗證。缺少憑證或驗證失敗時停止發布。舊開發版切換到正式身分時，macOS 可能再次要求授權。
