<p align="center"><img src="assets/brand/sharescreen-app-mac.svg" width="128" height="128" alt="ShareScreen 圖示：兩塊藍色區域，游標跨過中間的縫"></p>

# ShareScreen

ShareScreen 讓 Mac 與 Windows 11 電腦共用鍵鼠。兩台電腦可使用相同或不同的作業系統。由 Mac 主控 Windows 時，還能把一個 Windows 螢幕變成 Mac 的延伸桌面。它不限定筆電／桌機品牌或螢幕型號。

## 目前能做什麼

目前開發版本見 [VERSION](VERSION)。各項實機結果依下方驗收紀錄為準。

- **Windows 模式**：Mac 游標跨過螢幕邊界後，鍵盤與觸控板直接操作 Windows。已實機確認移動、點擊、打字、捲動、方向鍵與微軟注音切換。
- **Mac 延伸模式**：所選的 Windows 螢幕顯示獨立的 Mac 桌面（預設 1920×1080／30 fps，保持比例置中）。已實機確認首幀、視窗拖曳、鍵鼠與持續捲動的清晰度。
- **螢幕排列**：拖曳、吸附、縮放、命名、套用與保存。邏輯排列不修改 Windows 原生顯示設定。
- **配對與安全**：六位一次性配對碼、mutual TLS 1.3、固定憑證；私鑰由 Keychain／DPAPI 保護。
- **游標交接**：0.7.9 已錄製確認 Mac 主畫面與延伸畫面往返。0.9.2 新增 Windows → Mac 交接耗時，等待最新雙機複測。
- **剪貼簿**：連線期間 Mac 與 Windows 共用純文字剪貼簿，兩端需 0.9.1 以上。建議兩端更新至相同版本。Windows 在同步停用時不讀文字，開啟時從目前序號開始，忙碌時會重試。
- **尚未支援**：非 PNG 圖片自動同步、音訊、大檔續傳、UAC／鎖定畫面控制。

支援兩台電腦的連線，合計最多 8 個活動螢幕（Windows 最多 7 個）。Mac 的 Ctrl＋Option＋Escape 可緊急停止。

## 0.14.2 操作重點

啟用延伸時，若首幀逾時，程式會在連線、接收螢幕與畫質仍相符時自動重試一次。在「連線詳情」查看延伸就緒耗時與重試結果。停止或斷線即取消。游標診斷新增等待超過 50 ms 的事件比例，方便比較不同測試長度。

1. 兩端的「裝置」都能顯示或輸入配對碼，也能移除已配對裝置。在「首頁」開始共享，或填對方 IPv4 連線控制。按「螢幕」查看活動螢幕與位址。「設定」提供登入啟動及 PNG 選項。「診斷」顯示連線摘要。
2. Windows 主控端連線後，可在尚未啟用的控制視窗按 F8，視窗會縮成最右側螢幕的藍色邊條。移向藍邊進入對方主螢幕，從左側返回。Windows 若拒絕前景切換，請點擊藍邊。遠端操作時按 Esc 或在本機右鍵點藍邊可退出。仍可選用原本的前景控制視窗。
3. Mac 主控、Windows 接收且兩端均為 0.14.x，開啟共用剪貼簿即可傳送 16 MiB 以內的單一檔案。拖入 Mac「設定」的檔案區或 Windows 主視窗，也可按選檔按鈕。接收端選「另存」並指定新檔名與副檔名。檔案不經系統剪貼簿，不會自動開啟。接收端只保留最新一份，請確認另存後再傳下一份。中斷後須重送。
4. 自動同步圖片預設關閉。在 Windows「設定」勾選 PNG 後開始共享，連線後在 Mac「設定」開啟本次 PNG 同步。兩端同意後才同步新複製的原生 PNG，最多 4 MiB，單邊最多 8192 像素。僅提供 DIB 或 TIFF 的程式請改用傳檔。
5. Mac 可建立虛擬延伸桌面，Windows 可傳送已啟用的實體或虛擬桌面。Windows 主控的邊界功能僅處理鍵鼠。Windows 可直接選取另一個角色。確認後會自動停止目前角色並等待釋放，逾時八秒或按停止就取消。

### 裝置與畫質設定

- 在 Mac「裝置」新增或選取已配對電腦，再回「首頁」連線。切換前先中斷連線並套用或取消排列。各裝置分別記住排列、接收螢幕、畫質、鍵鼠與剪貼簿偏好。一次連一台。
- 在「螢幕」按「識別 Mac 螢幕」顯示兩秒編號。需要更改位置時，拖曳排列並套用。
- 在「設定」可反轉捲動、啟用加速，或在停止控制後交換 Windows 上的 Command 與 Control。Windows 主控視窗移出或失焦時暫停，按一下重新開始。
- 停止延伸後，於「設定」選 1080p、1440p 或 4K，搭配 30 或 60 fps。兩端需使用相同版本。自動模式先嘗試 HEVC，再依啟動結果切換 H.264 低延遲與 H.264 獨立幀。設定中的「使用獨立幀」可手動切換。Windows 分享所選螢幕到 Mac 時優先使用 H.264，編碼器無法啟動時使用 JPEG。診斷數字以實際傳輸為準。

## 0.12.0 雙向鍵鼠（開發版）

兩台各安裝對應的版本。Windows x64 使用 ShareScreenSetup-Windows-x64.exe，Mac 使用 ShareScreen-Mac.dmg。每台選擇一個角色，請先停止舊的控制或共享。

1. 接收端若是 Mac，選「接受控制」，選取可互通的本機位址；若是 Windows，在主視窗查看本機位址。首次使用按「顯示配對碼」。
2. 主控端若是 Windows，選「控制其他電腦」，填入對方 IPv4 和配對碼，按「配對」。Mac 可從工作區尋找裝置或手動輸入。確認接收端看到的是預期裝置，再允許配對。
3. Mac 接收端選取裝置、按「接受本次控制」並確認。授權僅允許該裝置連線一次，兩分鐘內需開始。Windows 接收端按「開始共享」。
4. Windows 主控端選擇配對裝置並按「連線並控制主螢幕」，在控制視窗內按一下啟用。請看著對方的實體螢幕操作。Esc 或失焦暫停，關閉控制視窗結束。Mac 主控端連線後套用排列並啟動鍵鼠控制。
5. Mac 接收端按 Ctrl＋Option＋Escape 或「停止並釋放輸入」結束。變更角色前先中斷。Windows 接收端可在管理視窗停止共享。

Windows 主控使用前景控制視窗或 F8 右側邊界。Mac 接收預設為主螢幕鍵鼠，另可勾選接收 Windows 畫面，這時 Windows 不會自動開啟鍵鼠控制視窗。舊版 Windows 反向控制流程仍可用。兩台 Windows 或兩台 Mac 的實體桌面操作仍待驗收。

## 如何安裝

從 [GitHub Releases](https://github.com/guan4tou2/ShareScreen/releases) 下載同版的兩份安裝檔。Mac 開啟 DMG，Windows x64 開啟 EXE。詳見 [雙端說明](docs/INSTALL_BOTH.txt)。

可從 Mac 選單列或 Windows「設定」按「檢查更新」。私人版本查詢、安裝與回退方式見[更新指南](docs/RELEASE.md)。

## Windows 控制 Mac（0.11.0 實驗功能）

兩端更新後，Windows 按「開始共享」，Mac 以一般模式連線，完成排列與輔助使用授權。停止原本的鍵鼠控制與延伸，按「讓 Windows 控制 Mac」，確認「僅允許本次」。Windows 在新視窗內按一下啟用。請看實體 Mac 主螢幕操作，控制視窗沒有預覽。Esc 或失焦暫停，關閉視窗結束。Mac 可按 Ctrl＋Option＋Escape 結束或「切回 Mac 主控」。斷線及睡眠都會撤銷本次允許。

## 各平台安裝

- **Mac**：開啟 `dist/ShareScreen-Mac.dmg`，把 ShareScreen 拖入「應用程式」。
- **Windows**：執行 `dist/ShareScreenSetup-Windows-x64.exe`，安裝後從開始功能表開啟 ShareScreen。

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

## 連線用途

雙方在已驗證的連線中交換鍵鼠、影像與文字能力。一般模式由 Mac 主控，剪貼簿可雙向使用。Windows 可透過控制視窗操作 Mac 主螢幕，需 Mac 每次同意。自動協商不會自行開始控制，也不會把未配對的裝置加入信任。

- Mac 在中斷連線後到「設定 → 連線用途」選擇「自動協商」或「僅剪貼簿」。
- Windows 先停止共享，再按「開始共享」或「僅剪貼簿」。登入時若已設定自動啟動，沿用 Windows 上次手動選擇的用途。
- 任一端限制為僅剪貼簿，兩端皆須 0.10.0 以上。Mac 可暫停同步。要恢復鍵鼠與畫面，請兩端都切回一般用途並重連。

## 建置與驗證

```sh
bash scripts/build_all.sh
```

一鍵流程依序檢查環境、執行測試、建置 Windows 安裝包、Mac App 與 DMG，最後核對所有成品。版本共用根目錄 VERSION；成功時 dist/build-status.json 為 complete 且有新的 dist/verification.json，失敗保留中斷階段並清掉舊驗證紀錄。流程不安裝或啟動程式。各個 scripts/verify.sh、make_windows.sh、make_app.sh、make_mac_dmg.sh、check_distribution.py 仍可獨立執行。

沿用 Cargo.lock、Rust、Xcode／Swift。verify 包含格式、clippy、Rust 與 Swift 測試；TLS 測試只使用 loopback 和 recorder，不注入系統鍵鼠。Mac 顯示偵測測試需要活動桌面；鎖定工作階段不可當成平台驗收成功。

Windows 原生 MSVC 與 macOS 自動封裝流程見 [CI/CD](.github/workflows/ci.yml) 與[發版指南](docs/RELEASE.md)。Mac 交叉建置使用官方 LLVM-MinGW 與 x86_64-pc-windows-gnullvm，工具鏈預設放在 ~/Library/Caches/ShareScreen/toolchains/，可用 SHARESCREEN_LLVM_MINGW 指定其他位置。scripts/make_dev_identity.sh 建立本機自簽簽章身分，搭配 SHARESCREEN_MAC_SIGN_IDENTITY 與 SHARESCREEN_MAC_SIGN_LOCAL=1 讓新版保留 macOS 權限授權；這不是可散布的正式簽章。詳細證據見 [VALIDATION.md](docs/VALIDATION.md)。

check_distribution 以唯讀方式掛載 DMG，核對整份 App、拖曳安裝捷徑、安裝說明、三處 Windows installer 與嵌入 payload 一致性，成功後產生 dist/verification.json 與 dist/SHA256SUMS。這不會安裝、啟動程式或授予權限，也不能替代 Windows 原生安裝與雙機驗收。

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
