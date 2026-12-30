<p align="center">
  <img src="assets/brand/sharescreen-app-mac.svg" width="112" height="112" alt="ShareScreen 圖示：兩塊藍色區域，游標跨過中間的縫">
</p>

<h1 align="center">ShareScreen</h1>

<p align="center">
  讓 Mac 與 Windows 11 共用鍵鼠、剪貼簿，並將任意 Windows 螢幕變成 Mac 獨立延伸桌面。<br>
  Rust 共用安全核心 × macOS SwiftUI × Windows 原生 Win32 / D3D11，不限定筆電或螢幕品牌。
</p>

<p align="center">
  <a href="VERSION">目前版本</a>、<a href="https://github.com/guan4tou2/ShareScreen/releases">下載 Releases</a>、<a href="docs/QUICK_START.md">雙機快速開始</a>、<a href="docs/ARCHITECTURE.md">架構文件</a>、<a href="docs/PLAN_0.15_ROADMAP.md">0.15 規劃書</a>
</p>

---

## 核心功能

> 目前開發版本見 [VERSION](VERSION)。各項功能的實機驗證狀態以 [docs/HARDWARE_ACCEPTANCE.md](docs/HARDWARE_ACCEPTANCE.md) 與 [docs/SPEC.md](docs/SPEC.md) 為準。

- **跨螢幕鍵鼠控制（各自顯示）**：Mac 游標移過螢幕邊界即直接操作 Windows（或跨平台雙向控制），支援點擊、拖曳、捲動、方向鍵、修飾鍵自訂與微軟注音中英切換（Shift / Caps / Fn）。
- **Mac 獨立延伸桌面**：將任意一個 Windows 螢幕變成 Mac 的獨立延伸桌面（非鏡像），可自由拖曳視窗與輸入，其餘螢幕維持原本 Windows 桌面；支援 1080p / 1440p / 4K、30 / 60 fps 與 HEVC / H.264 硬體編解碼、獨立游標圖層，且不修改 Windows 原生顯示設定。
- **視覺化螢幕排列**：以實際偵測的螢幕方塊拖曳排列、邊緣吸附、縫隙貼齊、縮放與命名，支援最多 8 個活動螢幕（Windows 最多 7 個），各裝置獨立保存偏好。
- **零信任加密與輸入安全**：
  - 六位一次性配對碼（SPAKE2）＋ 雙端確認 ＋ mutual TLS 1.3 憑證釘選。
  - 私鑰由 macOS Keychain 與 Windows DPAPI 保護，不經明文傳輸。
  - Windows 端採用**獨立 Guardian 程序**呼叫 `SendInput`，斷線、鎖定、崩潰或租約逾時（3 秒）時自動釋放全部按住的鍵鼠。
  - 隨時可按 `Ctrl + Option + Escape`（Mac）或 `Esc`（Windows 控制區）緊急停止。
- **剪貼簿與檔案**：連線期間支援雙向純文字剪貼簿（最高 256 KiB）與雙端同意的原生 PNG 圖片同步（最高 4 MiB）。0.15 起，在一台複製檔案、到另一台以鍵盤貼上（Mac ⌘V、Windows Ctrl+V）時才傳送，一次最多 32 個一般檔案、單檔最多 256 MiB，兩端都有進度視窗並可取消，收到的檔案不自動開啟。
- **連線診斷與自動選路**：顯示實際 TCP 端點、RTT、影像編碼／呈現 FPS 與系統網路介面；支援有線直連（如 USB4 / 乙太網路）優先與斷線自動備援。

### 尚未支援 / 已知限制

- 音訊同步、非 PNG 圖片自動同步、大檔斷點續傳、Internet 遠端連線、Windows UAC / 鎖定畫面控制（受 UIPI 限制）。
- 目前為開發簽章版本（Mac 為 ad-hoc／本機自簽、Windows 無 Authenticode），尚未持有正式 Developer ID 公證與發行憑證。

---

## 安裝與快速開始

從 [GitHub Releases](https://github.com/guan4tou2/ShareScreen/releases) 下載**相同版本**的雙端安裝檔：

| 平台 | 安裝檔 | 安裝方式 |
|---|---|---|
| **macOS** | `ShareScreen-Mac.dmg` | 開啟 DMG，將 `ShareScreen.app` 拖入「應用程式」；依介面提示授予**輔助使用**權限（延伸桌面另需**螢幕錄製**權限）。 |
| **Windows 11 (x64)** | `ShareScreenSetup-Windows-x64.exe` | 執行安裝精靈（安裝於目前使用者 LocalAppData，不提權、不改防火牆，移除時保留配對資料）。 |

### 首次連線 4 步驟

1. **配對**：在任一端的「裝置」頁按 **顯示配對碼**，於另一端輸入六位數字並在顯示端按 **允許此裝置**。
2. **連線**：接收端按 **開始共享**，主控端於「首頁」選擇已配對裝置並 **連線到裝置**（或手動填入區網 IPv4）。
3. **排列螢幕**：打開「螢幕」頁拖曳螢幕方塊到實際相對位置並套用（綠線代表游標可跨越的共同邊界）。
4. **開始使用**：按 **開始鍵鼠控制** 即可跨螢幕操作；若要延伸 Mac 桌面，選擇目標接收螢幕並切換至 **延伸桌面**。

> 詳細安裝與操作步驟請見 [docs/INSTALL_BOTH.txt](docs/INSTALL_BOTH.txt)、[docs/QUICK_START.md](docs/QUICK_START.md) 與 [docs/PAIRING.md](docs/PAIRING.md)。

---

## 快捷鍵與日常操作

| 操作 | 快捷鍵 / 方式 |
|---|---|
| 緊急停止並釋放所有鍵鼠（Mac） | `Ctrl + Option + Escape` |
| 暫時鎖定／解鎖游標在目前電腦（Mac） | `Ctrl + Option + L` |
| 切換側邊欄分頁（首頁、螢幕、設定） | `⌘1`–`⌘3`（Mac）、`Ctrl + 1`–`3`（Windows） |
| Windows 主控端收合為右側藍邊 | 控制視窗暫停時按 `F8`（`Esc` 或右鍵退出） |
| 退出 Windows 接收全螢幕視窗 | `Ctrl + Alt + Escape` 或右鍵選單 |

---

## 專案架構

```mermaid
flowchart LR
  UI[Mac SwiftUI 工作區] --> State[AppState / SessionBridge]
  State --> Core[sharescreen-core\n拓撲 / 排列 / 路由]
  State --> VD[VirtualDisplay + ScreenCaptureKit\nVideoToolbox HEVC/H.264]
  Core --> TLS[sharescreen-session\nmutual TLS 1.3 控制與影像通道]
  VD --> TLS
  TLS --> Win[sharescreen-windows\nWin32 管理視窗]
  Win --> Guard[獨立 Guardian 程序\n匿名 Pipe + SendInput]
  Win --> Recv[D3D11 / Media Foundation\n接收視窗與游標圖層]
```

| 路徑 | 責任 |
|---|---|
| `crates/sharescreen-core` | 顯示拓撲、磁性排列、游標路由、狀態機與 C ABI |
| `crates/sharescreen-protocol` | 有界訊息格式、版本與能力協商、序號與網路 metadata |
| `crates/sharescreen-session` | mutual TLS 1.3、SPAKE2 配對、信任釘選、租約護欄、獨立影像通道與診斷 |
| `crates/sharescreen-macos` | macOS 顯示器偵測與系統權限查詢 |
| `crates/sharescreen-windows` | Windows Win32 GUI、D3D11/MF 接收器、獨立 Guardian、網路探索與安裝程式 |
| `crates/sharescreen-sim` | Loopback 模擬與整合測試 CLI |
| `apps/macos` | SwiftUI 工作區、CGEventTap 路由、虛擬顯示器、串流與設定保存 |
| `scripts/` | 雙端 UI Token 生成（`workspace_ui.py`）、建置、封裝與分發一致性檢查 |

---

## 建置與驗證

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

---

## 延伸閱讀與文件索引

| 文件 | 說明 |
|---|---|
| [docs/SPEC.md](docs/SPEC.md) | 產品規格與 F01–F14 驗收狀態 |
| [docs/ARCHITECTURE.md](docs/ARCHITECTURE.md) | 系統架構、安全模型與影像／輸入管線 |
| [docs/PROTOCOL.md](docs/PROTOCOL.md) | 傳輸協定與訊息規範 |
| [docs/HARDWARE_ACCEPTANCE.md](docs/HARDWARE_ACCEPTANCE.md) | 雙機實機驗收矩陣與測試步驟 |
| [docs/PLAN_0.15_ROADMAP.md](docs/PLAN_0.15_ROADMAP.md) | 0.15 架構、編碼畫質與前端重構規劃書 |
| [docs/CODEC_BENCHMARK.md](docs/CODEC_BENCHMARK.md) | 桌面捲動編碼與解碼相容性實測 |
| [docs/CONNECTION_DETECTION.md](docs/CONNECTION_DETECTION.md) | 連線偵測、有線優先與網路限制 |
| [docs/decisions/](docs/decisions/) | 設計取捨與已撤回方案紀錄（ADR） |
| [CHANGELOG.md](CHANGELOG.md) | 各版本變更紀錄 |

---

## 授權與致謝

- 虛擬顯示器宣告沿用固定版本的 `VirtualDisplayKit` private declaration header（MIT License，見 [vendor/VirtualDisplayKit/ATTRIBUTION.md](vendor/VirtualDisplayKit/ATTRIBUTION.md)）。
- 本專案未複製 Display Share、Lan Mouse 或 Deskflow 的程式碼（見 [docs/decisions/0003-upstream-reuse.md](docs/decisions/0003-upstream-reuse.md)）。
