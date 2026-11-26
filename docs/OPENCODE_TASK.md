# OpenCode 實作委派

## 使用者補充（2026-10-12）

必須能像 Windows 多螢幕設定一樣自行拖曳調整三個螢幕排列，不能寫死左右順序。Mac SwiftUI 設定視窗加入拖曳排列、邊緣吸附、套用／取消／還原預設與持久化。支援上下及負座標；拒絕重疊／不連通配置；兩種模式沿用實體排列。對應 SPEC F12。

請讀取 docs/SPEC.md 與 docs/ARCHITECTURE.md，在目前空專案實作 ShareScreen。使用者明確要求透過 OpenCode 寫程式。直接建立檔案並驗證，不只提供建議。所有變更限定本目錄，不 commit/push，不修改全域設定，不取得或輸出憑證。

先完成可運行的 Rust workspace：topology/input routing、模式切換 reducer 與補償 effects、lease/watchdog、版本化與有界 protocol、設定驗證、模擬 CLI 與有意義的整合測試。包含負座標、混合 DPI、Dell mode binding、stale ACK、斷線按鍵釋放、無法进入未就緒 Mac mode、非法拓撲。優先少依賴，需 lockfile。

再完成 macOS SwiftUI menu bar app 和 Windows Rust Agent 的實際平台 adapter（至少顯示器偵測、SendInput，權限與錯誤路徑）。選定並實作 Mac 與 Rust 的連接方式，不留下假成功 TODO。可在本機完成的 native capture/virtual display / secure transport / receiver 盡量完成，但不可用 mock 冒充整合。缺少實機的項目清楚報告。未完成加密配對前禁止開放網路輸入；simulation 必須明示。

保留可直接執行 demo 的入口，README 臺灣繁體中文，docs/PROTOCOL.md、docs/VALIDATION.md 與實作狀態表。新增針對 macOS / Windows build 的 CI 與本機驗證脚本（如適用）。實際跑 cargo fmt、cargo test、cargo clippy，以及可用的 Swift build；修正失敗。不要安裝全域工具。最終列檔案、測試結果、限制和未完成項目。完整產品是目標，不要因已有骨架就停止；實機／平台不可用的功能明確標示，避免宣稱已交付成品。
