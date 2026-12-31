# ShareScreen

Mac 與 Windows 共用鍵鼠與延伸桌面。Rust workspace（`crates/`）加 SwiftUI（`apps/macos`）與 Win32（`crates/sharescreen-windows`）。

## 先讀哪一份

- 需求與驗收狀態：`docs/SPEC.md`。架構：`docs/ARCHITECTURE.md`。協定：`docs/PROTOCOL.md`。
- 安全威脅模型與 SSDLC：`docs/THREAT_MODEL.md`、`deny.toml`。0.15 執行規劃書：`docs/PLAN_0.15_ROADMAP.md`。
- 改介面前先讀 `docs/UI_GUIDELINES.md`：兩端共用的文字、色票與狀態寫在 `scripts/workspace_ui.py`，一端改版面時另一端同步或記下差異。
- 改游標、排列或上游重用前，先讀 `docs/decisions/`，避免重做已撤回的設計。
- 發版、版本號與無付費簽章原則：`docs/RELEASE.md`（不依賴付費商業憑證，以 `SHA256SUMS` 與本機自簽為主）。

## 不可違反

1. **輸入安全**：停止、斷線、鎖定或逾時時，先釋放按住的鍵鼠，再恢復本機路由。Windows 只有 guardian 能呼叫 `SendInput`。
2. **控制需要同意**：未配對的裝置不得送入輸入。重連不重播按鍵。會自動恢復控制的情況以 `docs/ARCHITECTURE.md` 與 `CHANGELOG.md` 已寫明的為限。
3. **失敗要回報**：平台 adapter 不用空函式回報成功。C ABI 匯出函式要攔截 panic（`docs/decisions/0004-ffi-panic-policy.md`）。
4. **協定相容**：改 `crates/sharescreen-protocol` 時，確認舊版對端仍能連線或收到明確的拒絕。
5. **不代替使用者操作實機**：安裝、啟動 App、開始控制或執行 `scripts/dual/` 會動到真實鍵鼠或另一台電腦，先取得同意。
6. **發版要授權**：main 的提交訊息含 `[preview]`，或推送 `v*-dev` 標籤，都會觸發發布。沒有要求時不要使用。

## 驗證與紀錄

- 依 `.claude/skills/verify/SKILL.md` 選擇檢查。測試、交叉編譯與封裝成功都不能代替實機驗收。
- 使用者看得到的變更寫進 `CHANGELOG.md` 的「未發佈」，沒有實機確認就寫「尚未實機驗收」。
- 實機結果寫進 `docs/hardware-runs/`，再更新 `docs/HARDWARE_ACCEPTANCE.md`。部分通過不擴張成整列通過。
