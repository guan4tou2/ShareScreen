# ShareScreen 安全威脅模型（SSDLC）

建立日期：2026-12-29（基線版本 `0.14.10`）
本文件定義 ShareScreen 的資產、信任邊界、STRIDE 威脅分析與現行／規劃中的緩解措施，作為 SSDLC 安全設計與審查依據。

---

## 1. 核心資產與安全目標

1. **本機輸入控制權**：鍵盤與滑鼠事件不得被未授權對端注入，亦不得在斷線／崩潰／鎖定時卡住按鍵。
2. **裝置私鑰與信任釘選**：私鑰不可外洩；信任關係僅由雙端使用者明確配對建立，可隨時撤銷。
3. **畫面與剪貼簿機密性**：延伸桌面畫面、剪貼簿文字／圖片、檔案傳輸不得以明文在區網傳送，亦不得寫入日誌或診斷摘要。
4. **分發與更新完整性**：即使未持有付費商業簽章憑證，本機建置與更新流程仍透過 SHA-256 雜湊核對成品一致性。

---

## 2. 信任邊界

```mermaid
flowchart LR
  subgraph Mac["macOS 主機（受 TCC / Keychain 保護）"]
    MacUI[SwiftUI 工作區] --> MacCore[Rust Core / Session]
    MacCore --> Keychain[(Keychain 私鑰)]
  end
  subgraph LAN["非信任區域網路 / 直連線"]
    TLS[mutual TLS 1.3 控制通道]
    VID[mutual TLS 1.3 影像通道]
    PAIR[SPAKE2 配對暫時通道]
  end
  subgraph Win["Windows 主機（受 DPAPI / UIPI 保護）"]
    WinAgent[ShareScreenAgent] --> Pipe[匿名 Pipe + 500ms Pulse]
    Pipe --> Guard[獨立 Guardian 程序]
    Guard --> OS[SendInput]
    WinAgent --> DPAPI[(DPAPI 私鑰)]
  end
  MacCore <--> TLS <--> WinAgent
  MacCore <--> VID <--> WinAgent
  MacCore <-.-> PAIR <-.-> WinAgent
```

- **邊界 A（區網傳輸）**：預設視為不可信網路（可能存在竊聽、偽造 mDNS 廣播、重播或半開連線攻擊）。
- **邊界 B（網路工作程序 ↔ 輸入注入）**：Windows 端將網路處理與 `SendInput` 分離為不同程序，由 Guardian 強制執行租約逾時與全鍵釋放。
- **邊界 C（FFI 邊界）**：Swift / C++ 與 Rust 透過 C ABI 互動，Rust 匯出點攔截 panic 防止未定義行為（見 `docs/decisions/0004-ffi-panic-policy.md`）。

---

## 3. STRIDE 威脅分析與緩解對照

| 威脅類別 | 具體攻擊場景 | 現行緩解措施 | 剩餘風險 / 0.15 強化項 |
|---|---|---|---|
| **S – 身分偽造 (Spoofing)** | 區網惡意節點偽造 `_sharescreen._tcp` mDNS 廣播，誘騙主控端連入或劫持輸入 | mDNS 僅提供位址提示，不建立信任；所有控制／影像／探測連線強制 mutual TLS 1.3 與 SHA-256 葉憑證釘選（`PinnedVerifier`）；配對使用 SPAKE2 + 本機精確 `request_id` 核准 | 0.15 已實作：平行重連探測每條路徑都做同指紋 mutual TLS，只有通過的那條建立 session；仍維持未配對零輸入 |
| **T – 資料竄改 (Tampering)** | 中間人竄改按鍵事件、剪貼簿內容、傳送中的檔案或更新檔 | TLS 1.3 加密與完整性保護；控制訊息檢查版本、session ID、generation 與單調序號；更新只開啟 Release 頁，由使用者下載並核對 `SHA256SUMS` | 0.15 已實作：檔案只在對方貼上時傳送，以 TLS 串流分段寫入 `0700` 暫存目錄下的 `0600` 檔案，只有對方宣告 `large-files` 時上限才是 256 MiB（否則 16 MiB），接收佇列最多 8 個；傳送端拒絕符號連結與非一般檔案；另存使用 `create_new` 不覆寫；中斷時刪除半成品，啟動時清除 24 小時以上的殘留；收到的檔案一律不自動開啟或執行 |
| **R – 否認與誤判 (Repudiation)** | 過期請求或非預期的角色切換導致使用者不知情被控制 | 所有切換／授權／配對要求皆帶一次性 token 與 generation；反向控制／雙向鍵鼠採一次性明確授權；斷線與睡眠撤銷授權 | 0.15 新增輕量狀態 HUD，確保模式切換、鎖定與暫停狀態對使用者即時可見 |
| **I – 資訊外洩 (Information Disclosure)** | 日誌、診斷摘要或剪貼簿外洩密碼、畫面或按鍵內容 | 日誌與診斷摘要採 allowlist，絕不記錄畫面、按鍵內容、配對碼或私鑰；密碼管理器標記機密的剪貼簿項目不傳送；游標軌跡錄製預設關閉且僅存本機 `0600` | 剪貼簿轉碼（TIFF/DIB → PNG）沿用 0.14 已有的機密標記排除（`ConcealedType`／`TransientType`）與 PNG 4 MiB 上限；0.15 檔案傳輸不經剪貼簿轉碼 |
| **D – 阻斷服務 (Denial of Service)** | 惡意超大封包、半開連線、高頻輸入塞滿佇列導致主機卡死或卡鍵 | 所有訊息長度與影像影格（6 MiB）皆有明確上限；事件 tap 僅用非阻塞有界佇列，滿載立即撤銷 session；最多 8 個獨立握手工作；3 秒 watchdog 與 Guardian 獨立釋放按鍵 | 0.15 已加入：固定種子的結構化畸形輸入測試（`crates/sharescreen-protocol/tests/malformed.rs`、`video.rs` 的 `malformed_tests`：超長長度、截斷 NALU、非法 UTF-8、深層巢狀、極端解析度、亂序與溢位序號、SSVIDEO1 標頭）；C++ 原生單元測試以 ASan＋UBSan 執行（`scripts/verify.sh` 與 CI 的 macOS 工作）；CI 加入 `cargo-deny`。尚未導入覆蓋率導向的 cargo-fuzz |
| **E – 權限提升 (Elevation of Privilege)** | 透過遠端輸入操作系統管理員視窗或提權安裝 | Windows 安裝於 LocalAppData 不提權、不改防火牆；`SendInput` 受 Windows UIPI 限制，刻意不繞過 UAC 或鎖定畫面；不開啟 wildcard listener | 維持最小權限原則；不為繞過 UIPI 申請高權限服務 |

---

## 4. 無付費簽章情境下的供應鏈與分發原則

因專案目前未持有 Apple Developer ID 與 Windows Authenticode 憑證：

1. **相依套件安全（SCA）**：CI 透過 `cargo-deny`（`deny.toml`）自動檢查 `Cargo.lock` 已知 CVE 與授權合規，`Cargo.lock` 強制 `--locked` 建置。
2. **成品完整性**：每次建置透過 `scripts/check_distribution.py` 驗證 DMG、App、Windows 安裝程式與內嵌 payload 一致性，並輸出 `dist/SHA256SUMS` 與 `dist/verification.json`。
3. **本機權限保留**：macOS 本機迭代可透過 `scripts/make_dev_identity.sh` 建立自簽開發身分保留 TCC 權限，明確標示不作為正式公證發布包。
