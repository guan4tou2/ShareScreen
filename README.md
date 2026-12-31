<p align="center">
  <img src="assets/brand/sharescreen-app-mac.svg" width="108" height="108" alt="ShareScreen 圖示：兩塊青色螢幕與綠色共同邊界，游標跨過中間的縫">
</p>

<h1 align="center">ShareScreen</h1>

<p align="center">
  跨系統共用鍵鼠、剪貼簿與檔案，並支援延伸桌面與畫面分享。<br>
  Rust 零信任安全核心，搭配 macOS SwiftUI 與 Windows 原生 Win32／D3D11。純區域網路直連，不需額外硬體，不限定筆電或螢幕品牌。
</p>

<p align="center">
  <a href="https://github.com/guan4tou2/ShareScreen/releases">下載</a>　
  <a href="#支援組合與能力">支援組合</a>　
  <a href="#為什麼選擇-sharescreen">為何選擇</a>　
  <a href="#快速開始">快速開始</a>　
  <a href="#專案架構">專案架構</a>　
  <a href="#開發與建置">開發與建置</a>
</p>

| 版本 | 平台 | 加密與配對 | 連線範圍 |
|---|---|---|---|
| 0.15.0 | macOS、Windows 11 | mTLS 1.3、SPAKE2 | 只走區域網路，不經雲端 |

## 支援組合與能力

兩端安裝同一個原生程式，配對後互相信任，連線時再決定由哪一台控制與接收：

| 主控端到接收端 | 鍵鼠與剪貼簿 | 延伸桌面／畫面分享 | 狀態 |
|---|---|---|---|
| Mac 到 Windows 11 | 雙向共用游標、修飾鍵自訂、微軟注音切換、剪貼簿與貼上傳檔 | 任一 Windows 螢幕作為 Mac 獨立延伸桌面（1080p、1440p、4K，30 或 60 fps，HEVC 或 H.264） | 主力驗證（部分項目待補測） |
| Mac 到 Mac | 跨入對方主螢幕（接收端一次性允許） | 接收端允許時，將另一台 Mac 主螢幕作為延伸桌面（1080p 低延遲） | 待雙機驗收 |
| Windows 到 Mac | 前景視窗或右側藍邊操作 Mac 主螢幕 | 經 Mac 同意後，將選取的 Windows 螢幕畫面分享至 Mac | 待雙機驗收 |
| Windows 到 Windows | 前景視窗或右側藍邊操作對方主螢幕 | 不支援 | 待雙機驗收 |

> 完整 F01–F22 需求與實機驗收狀態以 [docs/SPEC.md](docs/SPEC.md) 與 [docs/HARDWARE_ACCEPTANCE.md](docs/HARDWARE_ACCEPTANCE.md) 為準。

## 為什麼選擇 ShareScreen？

如果你同時在桌面上使用多台 Mac 或 Windows 11，常見痛點是兩組鍵鼠佔滿桌面、反覆插拔螢幕線或 KVM 切換器，或是買了硬體延伸棒卻仍需切換。ShareScreen 將軟體 KVM 與延伸桌面／畫面分享整合在一起，全程區域網路直連、不經雲端帳號，也不會修改 Windows 原生顯示器設定：

| 比較項目 | ShareScreen | 傳統軟體 KVM | 硬體延伸棒／擷取卡 | 一般遠端桌面 |
|---|---|---|---|---|
| 跨系統無縫鍵鼠與共用游標 | 內建（含微軟注音與修飾鍵自訂） | 支援 | 多數不支援 | 僅單向視窗操作 |
| 延伸桌面 / 畫面分享 | Mac 延伸到 Windows 或 Mac，Windows 分享畫面到 Mac | 不支援 | 需外接硬體 | 多為整機接管 |
| 跨機檔案傳送 | 複製後在目標機按 ⌘V 或 Ctrl+V 才傳送 | 多數需外掛 | 不支援 | 視工具而定 |
| 隱私與連線方式 | 區域網路直連、mTLS 1.3、不經雲端 | 視工具而定 | 本機硬體 | 常經雲端中繼 |
| 異常斷線輸入保護 | 獨立 Guardian 與 3 秒租約，逾時自動放鍵 | 偶發卡鍵風險 | 無鍵鼠控制 | 偶發卡鍵風險 |

## 核心特色

- 無縫鍵鼠與視覺化排列：游標跨過螢幕共同邊界即可操作另一台電腦，拖曳方塊排列、磁性吸附、縫隙貼齊與自訂命名（最多 8 個活動螢幕，Windows 最多 7 個），每台裝置獨立保存偏好。
- 在地輸入體驗：預設 `⌘C/V` 與 `Ctrl+C/V` 皆可操作 Windows，並支援微軟注音中英切換（Shift、Caps Lock 或 Fn）、邊緣防誤觸與 `Ctrl + Option + L` 游標鎖定。
- 剪貼簿與按貼上才傳檔（0.15）：連線期間支援雙向純文字（最高 256 KiB）與雙端同意的 PNG 圖片（最高 4 MiB），排除密碼管理工具的機密內容；複製檔案後在另一台按 `⌘V` 或 `Ctrl+V` 才啟動傳送（單次最多 32 個一般檔案、單檔最高 256 MiB），雙端顯示不搶焦點的進度視窗且不自動開啟。
- 零信任安全與防卡鍵護欄：六位一次性配對碼（SPAKE2）、雙端核對名稱與 mutual TLS 1.3 憑證釘選；私鑰由 macOS Keychain 與 Windows DPAPI 保護。Windows 端由獨立 Guardian 程序呼叫 `SendInput`，斷線、鎖定、崩潰或租約逾時（3 秒）即自動釋放全部按住的鍵鼠。
- 有線優先與即時診斷：自動偵測 USB4、Thunderbolt 或乙太網路直連並優先選路，斷線自動備援；介面即時呈現 TCP 端點、RTT、編碼與呈現 FPS。

## 簡易使用情境

```mermaid
flowchart LR
  subgraph L["本機桌面"]
    A["Mac / Windows 主螢幕"]
  end
  subgraph R["另一台電腦"]
    B["目標螢幕（獨立桌面 或 延伸 / 分享畫面）"]
    C["其餘螢幕（維持原系統桌面）"]
  end
  A -- "綠線共同邊界：鍵鼠 / 剪貼簿 / 貼上傳檔" --> B
```

1. 只共用鍵鼠：各自保持原本桌面，游標移過邊界就開始操作另一台電腦。
2. 延伸或分享畫面：將選定的 Windows 螢幕變成 Mac 獨立延伸桌面（或由接收端允許 Mac 延伸到 Mac、Windows 分享畫面到 Mac），其餘螢幕照常獨立工作。

## 快速開始

從 [GitHub Releases](https://github.com/guan4tou2/ShareScreen/releases) 下載相同版本的雙端安裝檔：

| 平台 | 安裝檔 | 安裝方式 |
|---|---|---|
| macOS | `ShareScreen-Mac.dmg` | 開啟 DMG，將 `ShareScreen.app` 拖入「應用程式」；依介面引導授予「輔助使用」權限（延伸桌面另需「螢幕錄製」權限）。 |
| Windows 11（x64） | `ShareScreenSetup-Windows-x64.exe` | 執行安裝精靈（安裝於目前使用者 `LocalAppData`，不提權、不改防火牆，移除時保留配對資料）。 |

### 首次連線 4 步驟

1. 配對：在任一端按 「顯示配對碼」，於另一端輸入六位數字，並在顯示端按 「允許此裝置」。
2. 連線：接收端保持待機或按 「開始共享」，主控端於「首頁」選擇已配對裝置並連線（或手動輸入區網 IPv4）。
3. 排列螢幕：在「螢幕」頁拖曳螢幕方塊到實際相對位置並套用（綠線代表游標可跨越的共同邊界）。
4. 開始使用：按 「開始鍵鼠控制」 即可跨螢幕操作；需要延伸桌面時選擇目標螢幕並切換至 「延伸桌面」。

> 詳細安裝與操作步驟見 [docs/QUICK_START.md](docs/QUICK_START.md)、[docs/PAIRING.md](docs/PAIRING.md) 與 [docs/INSTALL_BOTH.txt](docs/INSTALL_BOTH.txt)。

### 常用快捷鍵

| 操作 | 快捷鍵或方式 |
|---|---|
| 緊急停止並釋放所有鍵鼠（Mac） | `Ctrl + Option + Escape` |
| 暫時鎖定／解鎖游標在目前電腦（Mac） | `Ctrl + Option + L` |
| 切換主分頁（首頁／螢幕／設定） | `⌘1`–`⌘3`（Mac）、`Ctrl + 1`–`3`（Windows） |
| Windows 主控端收合為右側藍邊 | 控制視窗暫停時按 `F8`（`Esc` 或右鍵退出） |
| 退出 Windows 接收全螢幕視窗 | `Ctrl + Alt + Escape` 或右鍵選單 |

## 已知限制

- 尚未支援：音訊同步、非 PNG 圖片自動同步、大檔斷點續傳、跨 Internet 遠端連線。
- 系統安全限制：受 Windows UIPI 保護，無法操作 UAC 提權視窗與鎖定畫面。
- 簽章說明：目前為開發簽章版本（Mac 為 ad-hoc／本機自簽、Windows 無 Authenticode 憑證），所有釋出檔案均附 `SHA256SUMS` 供校驗。

## 專案架構

```mermaid
flowchart LR
  UI["Mac SwiftUI 工作區"] --> State["AppState / SessionBridge"]
  State --> Core["sharescreen-core\n拓撲 / 排列 / 路由"]
  State --> VD["VirtualDisplay + ScreenCaptureKit\nVideoToolbox HEVC/H.264"]
  Core --> TLS["sharescreen-session\nmutual TLS 1.3 控制與影像通道"]
  VD --> TLS
  TLS --> Win["sharescreen-windows\nWin32 管理視窗"]
  Win --> Guard["獨立 Guardian 程序\n匿名 Pipe + SendInput"]
  Win --> Recv["D3D11 / Media Foundation\n接收視窗與游標圖層"]
```

| 路徑 | 職責 |
|---|---|
| `crates/sharescreen-core` | 顯示拓撲、磁性排列、游標路由、狀態機與 C ABI |
| `crates/sharescreen-protocol` | 有界訊息格式、版本與能力協商、序號與網路 metadata |
| `crates/sharescreen-session` | mutual TLS 1.3、SPAKE2 配對、信任釘選、租約護欄、獨立影像通道與診斷 |
| `crates/sharescreen-macos` | macOS 顯示器偵測與系統權限查詢 |
| `crates/sharescreen-windows` | Windows Win32 GUI、D3D11/MF 接收器、獨立 Guardian、網路探索與安裝程式 |
| `crates/sharescreen-sim` | Loopback 模擬與整合測試 CLI |
| `apps/macos` | SwiftUI 工作區、CGEventTap 路由、虛擬顯示器、串流與設定保存 |
| `scripts/` | 雙端 UI Token 生成（`workspace_ui.py`）、建置、封裝與分發一致性檢查 |

## 開發與建置

在 macOS 開發環境（需安裝 Rust、Xcode／Swift；交叉建置 Windows 需 LLVM-MinGW 工具鏈）：

```sh
# 執行格式檢查、clippy、Rust 與 Swift 自動化測試
bash scripts/verify.sh

# 一鍵建置與驗證完整成品（Windows EXE + Mac App + DMG + SHA256SUMS）
bash scripts/build_all.sh
```

- 版本號以根目錄 [VERSION](VERSION) 為唯一來源。
- 本機開發可使用 `scripts/make_dev_identity.sh` 建立自簽身分，搭配 `SHARESCREEN_MAC_SIGN_IDENTITY` 與 `SHARESCREEN_MAC_SIGN_LOCAL=1` 保留 macOS TCC 權限授權。
- 自動化測試與封裝通過僅代表 `build-verified`，不可替代雙機實機驗收。

## 延伸閱讀與文件索引

| 文件 | 說明 |
|---|---|
| [docs/SPEC.md](docs/SPEC.md) | 產品規格與 F01–F22 驗收狀態 |
| [docs/ARCHITECTURE.md](docs/ARCHITECTURE.md) | 系統架構、安全模型與影像／輸入管線 |
| [docs/PROTOCOL.md](docs/PROTOCOL.md) | 傳輸協定與訊息規範 |
| [docs/UI_GUIDELINES.md](docs/UI_GUIDELINES.md) | Mac 與 Windows 雙端介面設計規範與比對工具 |
| [docs/HARDWARE_ACCEPTANCE.md](docs/HARDWARE_ACCEPTANCE.md) | 雙機實機驗收矩陣與測試步驟 |
| [docs/PLAN_0.15_ROADMAP.md](docs/PLAN_0.15_ROADMAP.md) | 0.15 架構、編碼畫質與前端重構規劃書 |
| [docs/CODEC_BENCHMARK.md](docs/CODEC_BENCHMARK.md) | 桌面捲動編碼與解碼相容性實測 |
| [docs/CONNECTION_DETECTION.md](docs/CONNECTION_DETECTION.md) | 連線偵測、有線優先與網路限制 |
| [docs/decisions/](docs/decisions/) | 設計取捨與已撤回方案紀錄（ADR） |
| [CHANGELOG.md](CHANGELOG.md) | 各版本變更紀錄 |

## 授權與致謝

- 虛擬顯示器宣告沿用固定版本的 `VirtualDisplayKit` private declaration header（MIT License，見 [vendor/VirtualDisplayKit/ATTRIBUTION.md](vendor/VirtualDisplayKit/ATTRIBUTION.md)）。
- 本專案未複製 Display Share、Lan Mouse 或 Deskflow 的程式碼（見 [docs/decisions/0003-upstream-reuse.md](docs/decisions/0003-upstream-reuse.md)）。
