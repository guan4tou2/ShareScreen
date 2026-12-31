---
name: verify
description: 驗證 ShareScreen 的改動。改完 Rust、Swift、Windows C++ 或打包腳本，宣稱完成或提交之前使用。
---

# 驗證 ShareScreen

先跑受影響的檢查，提交前再跑一次完整驗證。

| 改動 | 檢查 |
|---|---|
| 單一 Rust crate | `cargo test --locked -p <crate>`，再跑 `cargo clippy --locked -p <crate> --all-targets -- -D warnings` |
| `apps/macos` | 在該目錄跑 `swift test --filter <測試類別>`。用到新的 Rust 函式時，先 `cargo build --release -p sharescreen-core -p sharescreen-macos -p sharescreen-session` |
| Windows 幾何、游標、邊界（C++） | `bash scripts/check_receiver_geometry.sh` |
| Windows 介面控制項 | `python3 scripts/workspace_ui.py --check` |
| 任一端的介面（版面、文字、顏色、狀態） | 照 `docs/UI_GUIDELINES.md` 第 9、10 節：Mac 跑 `SHARESCREEN_UI_SNAPSHOT_DIR=<資料夾> swift test --filter UISnapshotTests`，Windows 跑 `scripts/capture_windows_ui.ps1`，逐頁比對兩端並更新第 8 節的差異表 |
| 打包或發版腳本 | `python3 scripts/test_build_all.py`、`python3 scripts/test_release.py` |
| 提交前 | `heavy bash scripts/verify.sh`（以背景執行） |

## 本機測不到的部分

- Windows 專屬測試只在 CI 的 `windows-latest` 執行。改到 `crates/sharescreen-windows` 時，本機通過不等於 Windows 通過；推送需要使用者授權。
- `verify.sh` 找不到 LLVM-MinGW 時會略過 Windows 介面測試的編譯。回報時要寫明略過。
- Mac 顯示偵測測試需要未鎖定的桌面。
- 鍵鼠控制、延伸桌面、配對與斷線釋放需要兩台實機。步驟見 `docs/HARDWARE_ACCEPTANCE.md`，由使用者操作或同意後才執行。

## 回報

列出跑了哪些指令、通過／失敗／略過的數量，以及需要使用者在實機確認的步驟。
