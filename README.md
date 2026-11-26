# ShareScreen

整合 Mac 與 Windows 11 的螢幕、鍵盤和觸控板；不限定筆電／桌機品牌或螢幕型號。

**0.6.6-dev 提供工作區引導、拖放吸附、可辨認／自訂的螢幕名稱、保持比例的延伸畫面，以及兩端一鍵複製診斷摘要。** 六位一次性配對碼與既有配對資料保留，完整指紋與手動憑證留在進階。Mac 主要介面與本次有線双機延伸已實測；0.5.2 接收端消除閃爍；0.5.3 短測後仍有模糊／卡頓，兩端 0.5.4 的持續捲動測試由使用者確認清楚順暢、鍵鼠正常，提供雙端影格與處理耗時量測。更多螢幕組合、Wi-Fi 與長時間負載仍需驗收。

0.6.1 的桌面切換與觸控板捲動已由使用者實測通過；Windows 返回 Mac 仍卡住。0.6.1 原有修正：一般擷取暫停保留連線與延伸，桌面切換／逾時有界復原；觸控板避免零像素轉成粗行數，並分散連續送出；Windows 回 Mac 的交接移動不重播。探索納入有效 Bridge link-local 候選。0.6.2 候選補上返程時略過交接前舊移動事件、穩定螢幕資訊快取與相同狀態不重排介面；不需更新 Windows。2026-10-21 使用者確認主 Mac 返程十次均正常；Dell 回歸仍有速度回報，未推定全項通過。

0.6.3 管理視窗不跳出已由使用者確認；Mac 往 Dell 仍會跳回 Mac 右側。0.6.4 候選扣除程式定位混入相對事件的位移，保留獨立延伸速度，跳位／拖曳仍待更新後實機驗收。只需更新 Mac。

0.5.6 修正 Mac 原生畫面跨越時略過中間 Windows 的路由。2026-10-15 有線雙機實測確認主 Mac 與 Dell 兩側皆可跨入 Latitude、操作並返回，Mac 視窗拖至 Dell 也正常；詳見 [本次驗收](docs/hardware-runs/2026-10-15.md)。

0.5.8 新增近距離縫隙提示／貼齊，以及各自保存的 Windows 游標與捲動速度；修正已接上方螢幕時漏吸附旁邊小縫隙。126 Rust／91 Swift 與完整封裝通過，Mac 速度調整／重開保存及貼齊／取消介面已實測；直接返程與偶發跳回仍待新版雙機驗收，Windows 0.5.7 可沿用。

0.6.0 重新整理「電腦／模式／排列」工作區，加入速度快捷選擇、綠色跨越邊界、線材／埠狀態、功能版本檢查及安裝檔另存。開啟自動連線後可在喚醒時尋找原電腦，恢復後仍需自行開始控制。Windows 新版修正半開握手阻塞服務監控；正式固定簽章與雙機恢復仍待相應憑證／實機驗收。

0.6.5 Windows方向鍵與Shift選取已由使用者實測正常；Mac↔Dell仍跳位及返程失敗。0.6.6候選撤回Mac延伸獨立加速與定位補償，恢復原生移動，並把舊位置過濾擴至所有Mac畫面交接。只需更新Mac，Windows0.6.5保留；跳位／拖曳待測，獨立延伸速度需求尚未完成。目前不支援 Mac ↔ Windows 剪貼簿同步；同一台 Mac 的主畫面與 Mac 延伸畫面仍共用 Mac 本機剪貼簿。

## 使用入口

- Mac：dist/ShareScreen-Mac.dmg，將 ShareScreen 拖入「應用程式」；也可開啟 dist/ShareScreen.app。工作區提供下一步、配對、排列、連接狀態與模式切換，設定可直接顯示同版 Windows 安裝檔。
- Windows：dist/ShareScreenSetup-Windows-x64.exe，安裝後從開始功能表開啟 ShareScreen；一次性配對碼、允許／拒絕、啟停與登入後啟動皆有圖形介面；手動憑證留在進階。
- Portable：dist/ShareScreenAgent-Windows-x64.zip，完整解壓後開啟 ShareScreenAgent.exe，保留隨附 DLL 和 licenses。
- [安裝](docs/INSTALLATION.md)、[雙機操作](docs/QUICK_START.md)、[連接偵測與限制](docs/CONNECTION_DETECTION.md)、[配對碼機制](docs/PAIRING.md)、[M4 設計](docs/M4_IMPLEMENTATION.md)。

Windows 模式下 Mac 鍵盤／觸控板跨畫面操作 Windows；Mac 模式下所選螢幕顯示 Mac 獨立延伸，其餘維持 Windows。螢幕可左右／上下拖曳、放開自動吸附、縮放、套用、保存及取消，名稱可修改；未連線時遠端方塊明確標為 DEMO。邏輯排列不修改 Windows 原生顯示設定。

支援一對 Mac／Windows、合計最多 8 個活動螢幕（Windows 最多 7 個）。一次可選一個內建或外接 Windows 螢幕接收固定 1920×1080／30fps 影像，依目標保持比例置中，必要時留黑邊，非原生 4K。支援一般 ANSI 實體鍵、左右鍵及捲動；微軟注音下單按 Caps／Fn 可映射中英文切換，不承諾所有媒體鍵、跨 OS 原樣手勢或 UAC 控制。Mac Ctrl＋Option＋Escape 可緊急停止。自動選擇預設關閉，使用者啟用後保存；重連仍需明確開始控制及 Mac 模式。

設定位於 ~/Library/Application Support/ShareScreen/config-v1.json，SHARESCREEN_CONFIG_PATH 可指定另一個資料夾；私鑰由 Keychain／DPAPI 保護。Windows 安裝在目前使用者的 LocalAppData，登入後啟動預設關閉，移除保留配對資料與額外檔案。

## 建置與驗證

```sh
bash scripts/build_all.sh
```

一鍵流程依序檢查環境、執行測試、建置 Windows 安裝包、Mac App 與 DMG，最後核對所有成品。版本共用根目錄 VERSION；成功時 dist/build-status.json 為 complete 且有新的 dist/verification.json，失敗保留中斷階段並清掉舊驗證紀錄。流程不安裝或啟動程式。各個 scripts/verify.sh、make_windows.sh、make_app.sh、make_mac_dmg.sh、check_distribution.py 仍可獨立執行。

沿用 Cargo.lock、Rust、Xcode／Swift。verify 包含格式、clippy、Rust 與 Swift 測試；TLS 測試只使用 loopback 和 recorder，不注入系統鍵鼠。Mac 顯示偵測測試需要活動桌面；鎖定工作階段不可當成平台驗收成功。

Windows 原生 MSVC 的建置與安裝包流程見 .github/workflows/ci.yml，CI 尚未推送或執行。Mac 交叉建置使用官方 LLVM-MinGW 與 x86_64-pc-windows-gnullvm，工具鏈預設放在 ~/Library/Caches/ShareScreen/toolchains/，可用 SHARESCREEN_LLVM_MINGW 指定其他位置。scripts/make_dev_identity.sh 建立本機自簽簽章身分，搭配 SHARESCREEN_MAC_SIGN_IDENTITY 與 SHARESCREEN_MAC_SIGN_LOCAL=1 讓新版保留 macOS 權限授權；這不是可散布的正式簽章。詳細證據見 [VALIDATION.md](docs/VALIDATION.md)。

check_distribution 以唯讀方式掛載 DMG，核對整份 App、拖曳安裝捷徑、安裝說明、三處 Windows installer、ZIP 與嵌入 payload 一致性，成功後產生 dist/verification.json。這不會安裝、啟動程式或授予權限，也不能替代 Windows 原生安裝與雙機驗收。

## 完成程度

| 能力 | 已完成的驗證 | 必要實機驗收 |
|---|---|---|
| 邏輯拓撲、DPI、排列保存與螢幕重新綁定 | Rust／Swift 行為測試 | 真實拖曳與換插孔 |
| mutual TLS、釘選、撤銷、輸入護欄與有界傳輸 | 真 TLS loopback 正負向測試 | Keychain／DPAPI 與實體鍵鼠 |
| Mac 虛擬螢幕／H.264、Windows 接收器／首幀交易 | 原生編譯／TLS；有線雙機首幀及使用者确认延伸拖曳、鍵鼠、無閃爍、畫質改善 | 更多比例／解析度、Wi-Fi、長時間負載 |
| 介面／IP／RTT／HDMI 類型、路徑選擇、IP 更新及探索 | Mac 唯讀、TLS、codec 與 UI 狀態測試 | Latitude／線路插拔／本機網路權限 |
| Windows GUI、通知區、安裝／移除及啟動選項 | Windows 原生交叉建置、安裝交易測試 | Windows 視窗、Registry、Start Menu |
| 獨立輸入保護程序 | 父程序突然退出的真子程序測試、失敗重試 | Windows 鎖定／解鎖與 SendInput |
| 開發 .app／.exe 安裝包 | 封裝、簽章完整性及 PE 依賴檢查 | 乾淨帳號安裝與移除 |
| 正式簽章／公證 | 尚未持有發行憑證 | 需要 Apple Developer ID／Windows code-signing 憑證 |

首批 MacBook Pro M2／Latitude 5430／Dell SE2722H 已實測有線加密連線、螢幕 inventory、排列保存、基本鍵鼠，以及 0.4.4 的微軟注音切換與 Mac 游標接管。0.5 Mac 已驗證主要介面、吸附／命名／取消、縮放捲動、配對表單及安裝檔入口；69 Swift tests 通過。0.5.1 已實際驗證 Mac 診斷預覽、兩個複製入口與貼入本機文件，完整一鍵封裝流程通過。使用者已完成 Windows 0.5.1／0.5.2 更新與啟動；Mac／Windows 0.5.4 的有線 Mac 延伸在持續捲動測試已由使用者確認清楚順暢、鍵鼠正常；捲動穩態 fps 與長時間效能仍未量測。診斷剪貼簿、更多螢幕組合與故障復原仍待分別實測。兩端是開發包：Mac ad-hoc／未公證、Windows 未 Authenticode，不能視為正式穩定發行版。具體證據與剩餘驗收見 [VALIDATION.md](docs/VALIDATION.md)、[HARDWARE_ACCEPTANCE.md](docs/HARDWARE_ACCEPTANCE.md)。

## 專案結構

| 位置 | 責任 |
|---|---|
| crates/sharescreen-core | 拓撲、排列、reducer 與 C ABI |
| crates/sharescreen-protocol | 有界訊息、版本、序號與 monitor／network metadata |
| crates/sharescreen-session | TLS、信任、租約、輸入護欄、獨立影像通道與 probe |
| crates/sharescreen-macos | 顯示偵測與權限查詢 |
| crates/sharescreen-windows | Win32 GUI／接收器、guardian、網路探索與安裝 |
| apps/macos | SwiftUI、事件擷取、路由、虛擬顯示器、串流及設定 |
| docs | [規格](docs/SPEC.md)、[架構](docs/ARCHITECTURE.md)、[協定](docs/PROTOCOL.md)及驗收 |

OpenCode 建立主要 core／session 程式，後續平台整合與修正由本地代理完成。虛擬顯示器使用固定 VirtualDisplayKit revision 的 private declaration header，保留 MIT 授權／attribution；沒有複製 Display Share、Lan Mouse 或 Deskflow 程式碼。

0.5.2 改善 Mac 虛擬顯示器註冊檢查，保持原有實體螢幕／主畫面擷取拒絕與取消保護；Windows 0.5.1 仍可互通。使用者已確認 0.5.1 的跨兩台 Windows 螢幕、打字、微軟注音切換與 Mac 游標接管正常；本次兩端 0.5.4 已完成有線延伸首幀、雙端量測與使用者持續捲動效果確認，詳見 [2026-10-14 實機紀錄](docs/hardware-runs/2026-10-14.md)。
