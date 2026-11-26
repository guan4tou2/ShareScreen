# ShareScreen

ShareScreen 讓一台 Mac 與一台 Windows 11 電腦共用 Mac 的鍵盤與觸控板，並可把一個 Windows 螢幕變成 Mac 的延伸桌面。它不限定筆電／桌機品牌或螢幕型號。

## 目前能做什麼

目前版本：Mac 0.6.6-dev、Windows 0.6.5，都是開發包（未公證、未 Authenticode）。0.7 開發中。

- **Windows 模式**：Mac 游標跨過螢幕邊界後，鍵盤與觸控板直接操作 Windows。已實機確認移動、點擊、打字、捲動、方向鍵與微軟注音切換。
- **Mac 延伸模式**：所選的 Windows 螢幕顯示獨立的 Mac 桌面（固定 1920×1080／30 fps，保持比例置中）。已實機確認首幀、視窗拖曳、鍵鼠與持續捲動的清晰度。
- **螢幕排列**：拖曳、吸附、縮放、命名、套用與保存。邏輯排列不修改 Windows 原生顯示設定。
- **配對與安全**：六位一次性配對碼、mutual TLS 1.3、固定憑證；私鑰由 Keychain／DPAPI 保護。
- **已知問題**：Mac 主畫面與 Mac 延伸畫面之間跨越時，游標會跳回或卡住（0.6.3 起，0.6.6 修正待實機）。
- **剪貼簿**：連線期間 Mac 與 Windows 共用純文字剪貼簿（0.9.1，兩端都需更新；實機驗收中）。
- **尚未支援**：剪貼簿的圖片與檔案、音訊、檔案傳送、原生 4K、UAC／鎖定畫面控制。

支援一對 Mac／Windows，合計最多 8 個活動螢幕（Windows 最多 7 個）。Mac 的 Ctrl＋Option＋Escape 可緊急停止。

## 如何安裝

- **Mac**：開啟 `dist/ShareScreen-Mac.dmg`，把 ShareScreen 拖入「應用程式」。
- **Windows**：執行 `dist/ShareScreenSetup-Windows-x64.exe`，安裝後從開始功能表開啟 ShareScreen。
- **Windows 免安裝**：完整解壓 `dist/ShareScreenAgent-Windows-x64.zip`，開啟 `ShareScreenAgent.exe`，保留隨附的 DLL 與 licenses。

說明文件：[安裝](docs/INSTALLATION.md)、[雙機操作](docs/QUICK_START.md)、[配對碼](docs/PAIRING.md)、[連接偵測與限制](docs/CONNECTION_DETECTION.md)。

## 文件

| 文件 | 內容 |
|---|---|
| [docs/SPEC.md](docs/SPEC.md) | 目前有效的需求與每項的驗收狀態 |
| [docs/SPEC_0.7_IMPROVEMENT.md](docs/SPEC_0.7_IMPROVEMENT.md) | 0.7 改善需求與進度 |
| [docs/ARCHITECTURE.md](docs/ARCHITECTURE.md) | 目前架構 |
| [docs/PROTOCOL.md](docs/PROTOCOL.md) | 傳輸協定 |
| [docs/HARDWARE_ACCEPTANCE.md](docs/HARDWARE_ACCEPTANCE.md) | 實機驗收矩陣與步驟 |
| [docs/VALIDATION.md](docs/VALIDATION.md)、[docs/hardware-runs/](docs/hardware-runs/) | 逐次驗證與實機證據 |
| [docs/decisions/](docs/decisions/) | 已撤回或關於取捨的設計決策 |
| [CHANGELOG.md](CHANGELOG.md) | 各版本的變更與當時的實機結果 |

## 使用說明

- Windows 模式下，Mac 鍵盤／觸控板跨畫面操作 Windows。Mac 模式下，所選螢幕顯示 Mac 獨立延伸，其餘維持 Windows。
- 未連線時，排列畫面的遠端方塊標為 DEMO。
- 微軟注音下，單按 Caps／Fn 可映射成中英文切換。不承諾所有媒體鍵或跨 OS 的原樣手勢。
- 自動選擇連線預設關閉，使用者啟用後保存。重連後仍需明確開始控制與 Mac 模式。
- Mac 設定位於 `~/Library/Application Support/ShareScreen/config-v1.json`；`SHARESCREEN_CONFIG_PATH` 可指定另一個資料夾。
- Windows 安裝在目前使用者的 LocalAppData；登入後啟動預設關閉；移除時保留配對資料與額外檔案。
- 同一台 Mac 的主畫面與 Mac 延伸畫面共用 Mac 本機剪貼簿。

## 建置與驗證

```sh
bash scripts/build_all.sh
```

一鍵流程依序檢查環境、執行測試、建置 Windows 安裝包、Mac App 與 DMG，最後核對所有成品。版本共用根目錄 VERSION；成功時 dist/build-status.json 為 complete 且有新的 dist/verification.json，失敗保留中斷階段並清掉舊驗證紀錄。流程不安裝或啟動程式。各個 scripts/verify.sh、make_windows.sh、make_app.sh、make_mac_dmg.sh、check_distribution.py 仍可獨立執行。

沿用 Cargo.lock、Rust、Xcode／Swift。verify 包含格式、clippy、Rust 與 Swift 測試；TLS 測試只使用 loopback 和 recorder，不注入系統鍵鼠。Mac 顯示偵測測試需要活動桌面；鎖定工作階段不可當成平台驗收成功。

Windows 原生 MSVC 的建置與安裝包流程見 .github/workflows/ci.yml，CI 尚未推送或執行。Mac 交叉建置使用官方 LLVM-MinGW 與 x86_64-pc-windows-gnullvm，工具鏈預設放在 ~/Library/Caches/ShareScreen/toolchains/，可用 SHARESCREEN_LLVM_MINGW 指定其他位置。scripts/make_dev_identity.sh 建立本機自簽簽章身分，搭配 SHARESCREEN_MAC_SIGN_IDENTITY 與 SHARESCREEN_MAC_SIGN_LOCAL=1 讓新版保留 macOS 權限授權；這不是可散布的正式簽章。詳細證據見 [VALIDATION.md](docs/VALIDATION.md)。

check_distribution 以唯讀方式掛載 DMG，核對整份 App、拖曳安裝捷徑、安裝說明、三處 Windows installer、ZIP 與嵌入 payload 一致性，成功後產生 dist/verification.json 與 dist/SHA256SUMS。這不會安裝、啟動程式或授予權限，也不能替代 Windows 原生安裝與雙機驗收。

## 完成程度

| 能力 | 已完成的驗證 | 必要實機驗收 |
|---|---|---|
| 邏輯拓撲、DPI、排列保存與螢幕重新綁定 | Rust／Swift 行為測試 | 真實拖曳與換插孔 |
| mutual TLS、釘選、撤銷、輸入護欄與有界傳輸 | 真 TLS loopback 正負向測試 | Keychain／DPAPI 與實體鍵鼠 |
| Mac 虛擬螢幕／H.264、Windows 接收器／首幀交易 | 原生編譯／TLS；有線雙機首幀及使用者確認延伸拖曳、鍵鼠、無閃爍、畫質改善 | 更多比例／解析度、Wi-Fi、長時間負載 |
| 介面／IP／RTT／HDMI 類型、路徑選擇、IP 更新及探索 | Mac 唯讀、TLS、codec 與 UI 狀態測試 | Latitude／線路插拔／本機網路權限 |
| Windows GUI、通知區、安裝／移除及啟動選項 | Windows 原生交叉建置、安裝交易測試 | Windows 視窗、Registry、Start Menu |
| 獨立輸入保護程序 | 父程序突然退出的真子程序測試、失敗重試 | Windows 鎖定／解鎖與 SendInput |
| 開發 .app／.exe 安裝包 | 封裝、簽章完整性及 PE 依賴檢查 | 乾淨帳號安裝與移除 |
| 正式簽章／公證 | 尚未持有發行憑證 | 需要 Apple Developer ID／Windows code-signing 憑證 |

每項需求的狀態見 [docs/SPEC.md](docs/SPEC.md) 第 3 節；實機驗收矩陣見 [docs/HARDWARE_ACCEPTANCE.md](docs/HARDWARE_ACCEPTANCE.md)。

## 專案結構

| 位置 | 責任 |
|---|---|
| crates/sharescreen-core | 拓撲、排列、reducer 與 C ABI |
| crates/sharescreen-protocol | 有界訊息、版本、序號與 monitor／network metadata |
| crates/sharescreen-session | TLS、信任、租約、輸入護欄、獨立影像通道與 probe |
| crates/sharescreen-macos | 顯示偵測與權限查詢 |
| crates/sharescreen-windows | Win32 GUI／接收器、guardian、網路探索與安裝 |
| crates/sharescreen-sim | loopback 模擬 CLI |
| apps/macos | SwiftUI、事件擷取、路由、虛擬顯示器、串流及設定 |
| docs | 規格、架構、協定、驗收與決策紀錄 |

虛擬顯示器使用固定 VirtualDisplayKit revision 的 private declaration header，保留 MIT 授權／attribution。專案沒有複製 Display Share、Lan Mouse 或 Deskflow 的程式碼（見 [docs/decisions/0003](docs/decisions/0003-upstream-reuse.md)）。
