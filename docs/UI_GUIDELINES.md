# ShareScreen 介面規範（Mac 與 Windows）

本文件說明兩個 App 的介面怎樣保持一致：哪些內容由同一份來源產生、每頁放什麼、視覺與文案規則、每種狀態要怎樣設計，以及改介面時的流程與比對工具。

- 架構與介面生命週期：[ARCHITECTURE.md](ARCHITECTURE.md) 第 9 節。
- 0.15 介面重構的任務與進度：[PLAN_0.15_ROADMAP.md](PLAN_0.15_ROADMAP.md) Phase 4、Phase 5。
- 實機驗收（主題、朗讀程式、DPI）：[HARDWARE_ACCEPTANCE.md](HARDWARE_ACCEPTANCE.md) 第 14 節。

## 1. 單一來源：`scripts/workspace_ui.py`

兩端看得到的文字、色票、尺寸和畫面狀態都寫在 `scripts/workspace_ui.py`。這個腳本產生兩個檔案，兩個檔案都不要手改：

| 產物 | 使用端 |
|---|---|
| `apps/macos/Sources/ShareScreenApp/WorkspaceUI.swift` | Mac（`WorkspaceUI.home`、`WorkspaceUI.colorAccent`…） |
| `crates/sharescreen-windows/native/workspace_ui.hpp` | Windows（`WorkspaceUI::home`、`darkPalette`…，另有 `utf8::` 版本） |

| 區塊 | 內容 | 腳本檢查的項目 |
|---|---|---|
| `items` | 分頁名稱、按鈕、狀態詞、連線圖文字、配對步驟 | 無 |
| `dark`／`light` | 依用途命名的顏色（`window`、`card`、`ink`、`muted`、`accent`、`ok`、`warn`、`danger`…） | 兩套主題的名稱相同；文字對所有底色至少 4.5:1（WCAG AA）；白字對 `accent`、`danger` 至少 4.5:1 |
| `metrics` | 圓角、字級、間距 | 無 |
| `states` | 每個畫面狀態的標題與主要動作 | 主要動作必須是已定義的按鈕名稱 |

規則：

1. 兩端都會顯示的文字，一律先加進 `items`，再由兩端引用。只在一端出現的文字（例如 Mac 權限、Windows 登入後啟動）可以留在該端的程式裡。
2. 改完執行 `python3 scripts/workspace_ui.py` 重新產生檔案，再執行 `python3 scripts/workspace_ui.py --check` 確認產物與腳本一致。`verify.sh` 會跑同一項檢查。
3. 顏色只用依用途命名的 token，不在程式裡寫色碼。兩端只有一套深色色票；Windows 開啟系統高對比時改用系統色。

## 2. 視窗骨架

兩端都用同一個骨架：

| 區域 | 內容 | Mac | Windows |
|---|---|---|---|
| 側邊欄 | 首頁、螢幕、設定三個分頁；填色面板，不加外框 | ⌘1–⌘3 | Ctrl+1–3 |
| 側邊欄底部 | 這台電腦的名稱，下面寫「這台電腦」 | 有 | 有 |
| 頁首 | 單列：頁面標題、緊接在右的狀態膠囊（按下開啟連線詳情）、本頁動作、進行中時最右邊的停止按鈕。錯誤時標題下方多一行說明 | 有 | 有 |
| 內容 | 卡片，由上往下排 | `ScrollView` | 設定頁用滑鼠滾輪與 Page Up／Page Down 捲動 |
| 頁尾 | 只有 Windows：關閉視窗的說明與「結束 ShareScreen」 | 無（選單列結束） | 有 |

浮動視窗（狀態提示、貼上檔案進度）一律不搶焦點：Mac 用 `nonactivatingPanel`，Windows 用 `WS_EX_NOACTIVATE`。

## 3. 各頁內容

「兩端都有」的項目要用相同名稱、相同順序。「只在一端」的項目要能說出平台原因；說不出原因的就是差異，記到第 8 節。

### 首頁

1. 連線圖：左邊這台電腦，右邊對方電腦，中間是連線狀態與下一步提示（`link*`、`host*` 文字）。
2. 配對／連線／控制三個步驟。
3. 依狀態顯示：未配對時顯示配對精靈；已配對時顯示裝置與「連線到裝置」；連線後顯示控制與顯示模式。
4. 已配對裝置、「顯示配對碼」「輸入對方的配對碼」。

### 螢幕

1. 排列畫布：拖曳螢幕方塊、自動貼齊、縮放。
2. 點選螢幕後的資訊（名稱、尺寸、延伸設定）。
3. 套用、取消、還原預設、重新偵測。
4. 未連線時，兩端都只顯示同一張說明卡片（`screensEmptyTitle`、`screensEmptyBody`）與「到首頁連線」，不顯示排列畫布；Windows 另有「設定延伸桌面…」。

### 設定

由上往下：連線與啟動、共用剪貼簿與檔案、（只在 Mac）Mac 權限、鍵盤與滑鼠、畫面與延伸桌面、安裝與版本、診斷。卡片間距 12。

- 「連線與啟動」「共用剪貼簿與檔案」固定展開，其餘卡片可收合：整個標題列都是按鈕，依序是圖示、標題、摘要（展開與收合都顯示）、箭頭（`iconExpanded`／`iconCollapsed`）。預設只展開「鍵盤與滑鼠」。
- 卡片圖示放在 26×26 的 `accentTint` 圓角方塊裡，圖示用 `accentInk`（Mac 的 `SectionIcon`）。
- 下拉選單寬度配合目前的選項，底色 `well`、1 px `line` 外框，和輸入框相同（Mac 的 `WorkspaceMenuPicker`）；打開後用系統選單。

只在一端出現、而且有平台原因的項目：

| 項目 | 只在 | 原因 |
|---|---|---|
| Mac 權限（鍵鼠控制、螢幕錄製） | Mac | macOS TCC 權限 |
| 延伸畫質情境 | Mac | 延伸桌面由 Mac 主控端編碼 |
| 共用剪貼簿開關 | Mac | 由 Mac 主控端決定；Windows 只說明現況 |
| 頁尾「結束 ShareScreen」 | Windows | Mac 從選單列結束 |

兩端的開關外觀相同：文字在左，緊接著開關，開啟時是 `accent` 軌道，關閉時是 `line` 軌道。Windows 以自繪的勾選框呈現，系統仍把它當勾選框朗讀。兩端都有的開關要用 `workspace_ui.py` 的同一個名稱，例如 `loginLaunch`「登入後自動開啟 ShareScreen」與 `statusHints`「狀態提示」。

## 4. 視覺規則

- **字級只有三種**：`fontCaption` 12、`fontBody` 14、`fontTitle` 24。粗體只用在標題。
- **單一深色主題（柔霧青）**：兩端統一使用同一套深色色票（不區分淺色／深色切換），Mac 透過 `.preferredColorScheme(.dark)` 鎖定原生控制項外觀，Windows 保留系統高對比模式優先覆蓋。
- **底色階梯**：`window` < `sidebar` < `card` < `well` < `hover`，由暗到亮。每一階的差距要大到能看出滑鼠移過。不在程式裡寫色碼，也不用系統色（`.orange`、`.green`、`Color.red`、`.accentColor`）。
- **顏色依用途使用**：

  | Token | 用途 | 不能用在 |
  |---|---|---|
  | `accent`／`accentHover` | 主按鈕的填色與懸停，白字 | 文字 |
  | `accentTint`＋`accentInk` | 選中的底色與它上面的文字、圖示、邊框 | 一般按鈕 |
  | `ok`＋`okTint` | 已完成、已連線、已授權的狀態點與文字，放在 `okTint` 或卡片上 | 填滿按鈕 |
  | `warn`＋`warnTint` | 未連線、待機、示範資料、缺權限 | 錯誤 |
  | `dangerInk`＋`dangerTint` | 錯誤訊息的文字與底色 | 按鈕填色 |
  | `danger`／`dangerHover` | 只用在「停止控制」「停止共享」這類緊急停止按鈕的填色，白字 | 文字、移除裝置、拒絕 |
  | `muted` | 一般說明與停用的文字 | 狀態 |
  | `focusRing` | 鍵盤焦點的 2 px 外框 | 裝飾 |

  `workspace_ui.py` 會檢查每一組文字對底色至少 4.5:1（包含懸停與各種 Tint）、白字對每個按鈕填色至少 4.5:1、`focusRing` 對底色至少 3:1。新增組合時先加進檢查。
- **按鈕**：
  - 主按鈕：每頁最多一顆。`accent` 填色加白字，懸停改 `accentHover`。停用時改成 `well` 底加 `muted` 字，不用半透明。
  - 次要按鈕：`well` 填色、1 px `line` 邊框、`ink` 文字。懸停時改 `hover` 底，邊框改 `accentInk`。
  - 停止按鈕：`danger` 填色加白字，懸停改 `dangerHover`。移除裝置、拒絕配對用次要按鈕，再用確認對話框保護。
- **選中**：側邊欄分頁、顯示模式、選取的螢幕都用 `accentTint` 底、1.5 px `accent` 邊框，圖示與標題用 `accentInk`。
- **狀態**：頁首狀態膠囊、權限摘要、連線品質、錯誤橫幅都用「對應的 Tint 底色＋同色系的狀態點與文字」。狀態點不閃爍、不呼吸。
- **焦點**：每個可用鍵盤聚焦的元件，聚焦時顯示 2 px `focusRing` 外框。
- **圓角與間距**：`radiusWindow` 14、`radiusCard` 12、`radiusControl` 8、`cardPadding` 20、`sectionGap` 16。
- **圖示**：Mac 用 SF Symbols，Windows 用 Phosphor Icons。對照表在 `workspace_ui.py` 的 `icons`，每個用途一列，寫明兩端各用哪個圖示；兩端都從這裡取，不要各自挑。Windows 只內嵌表中的字形：改了表就執行 `scripts/phosphor_subset.py <Phosphor.ttf>` 重新產生 `phosphor_icons.hpp`，`--check` 會發現兩邊不一致。授權在 `vendor/phosphor/`，打包時由 `collect_licenses.py` 帶進安裝包。
- **禁止**：紫色漸層、套版三張功能卡、標題上方的小字分類、裝飾性的類別膠囊、行內用 `·` `•` 分隔、裝飾性箭頭、脈衝圖示、發光文字、裝飾性表情符號、假儀表板、大段文字牆、虛構人名。

## 5. 狀態

每一頁都要設計好每一種狀態，切換狀態時版面不能跳動：

| 狀態 | 要求 |
|---|---|
| 空狀態 | 說明為什麼是空的，並給出下一步（例如「尚未取得螢幕資訊」加「重新偵測」） |
| 載入中 | 顯示正在做什麼；超過 1 秒的工作要能取消 |
| 錯誤 | 白話說明原因與處理方式；不顯示原始錯誤字串（例如 `json malformed`） |
| 停用 | 控制項灰掉，並說明為什麼不能用 |
| 未連線、示範 | 用 `warn` 標明是示範資料 |

`workspace_ui.py` 的 `states` 列出兩端共用的畫面狀態。新增狀態時，兩端要一起實作。

## 6. 文案

- 臺灣繁體中文，全形標點；技術名詞與產品名稱保留原文。
- 按鈕用動詞開頭，兩端用同一個詞（`items` 裡的 `startSharing`、`connectDevice`…）。
- 按下後會開新視窗或對話框的按鈕，名稱後面加「…」。
- 句子短，一句說一件事；長說明改成滑鼠停留提示。
- 不寫「失敗」來描述使用者自己取消的動作，要寫「已取消」。

## 7. 無障礙

- 對比由 `workspace_ui.py` 檢查；深色色票與 Windows 系統高對比都要實際看過。系統設成淺色時，兩端仍要顯示深色。
- 每個可操作的元件都要有名稱：Mac 用 `accessibilityLabel`；Windows 自繪控制項用視窗文字或 MSAA 角色（參考 `paste_panel.hpp`、側邊欄分頁）。
- 只靠鍵盤就能操作：分頁快捷鍵、Tab 順序、Esc 關閉對話框。
- 動畫要遵守「減少動態效果」設定。

## 8. 已知差異（2026-12-31 比對）

第一次比對：Windows 安裝版 `0a1bfdc`（0.14.10-dev），Mac 為 `62f1f0a` 的原始碼。之後的狀態依 PR #6、#7 與 [12-31 實機紀錄](hardware-runs/2026-12-31.md) 更新。修正後把狀態改成「已修正」並寫上 commit 或 PR。

| # | 差異 | 端 | 狀態 |
|---|---|---|---|
| 1 | 首頁殘留角色切換的空框與「連線到已啟用共享的裝置」 | Windows | 已修正（PR #6） |
| 2 | 「螢幕」頁下半部是一大塊診斷文字框；Mac 把同樣的資訊放在「設定 → 診斷」 | Windows | 已修正：移到設定頁最後的「診斷」卡片，Windows 實機已確認（[12-31](hardware-runs/2026-12-31.md)） |
| 3 | 設定頁沒有「診斷」區與「安裝與版本」區 | Windows | 已修正（PR #6）：兩張卡片都已加入 |
| 4 | 側邊欄、設定卡片標題、側邊欄底部電腦名稱沒有圖示 | Windows | 已修正：改用 `workspace_ui.py` 的 `icons` 對照表與內嵌的 Phosphor 字形，2026-12-31 實機確認 |
| 5 | 頁首配置不同 | 兩端 | 已修正（PR #8）：兩端都是單列的標題、狀態膠囊與動作，Windows 實機量到膠囊與標題垂直中心差 0 px。刻意保留的差異：Windows 的配對／連線／控制步驟留在首頁連線圖裡，因為 Windows 頁首高度不夠 |
| 6 | 未連線時頁首副標用綠色 | Windows | 已修正：只有已連線才用綠色，待機等待連線用 `warn`（與 PR #6 相同），Windows 實機已確認（[12-31](hardware-runs/2026-12-31.md)） |
| 7 | 「設定延伸桌面…」在螢幕頁和設定頁各有一個 | Windows | 已修正：只留在螢幕頁，設定頁的說明指向它，Windows 實機已確認（[12-31](hardware-runs/2026-12-31.md)） |
| 8 | 設定頁捲動後，控制項疊到頁首與頁尾 | Windows | 已修正：父視窗的 WS_CLIPCHILDREN 會跳過整個子視窗矩形，所以捲到可視區外或被上下緣切到的控制項改移到畫面外。2026-12-31 實機用滾輪捲動確認沒有殘影 |
| 9 | 設定「共用剪貼簿與檔案」沒有說明複製貼上檔案 | Mac | 已修正（`62f1f0a`） |
| 10 | 同一個開關兩端名稱不同：登入啟動、狀態提示；這些文字沒有放進 `workspace_ui.py` | 兩端 | 已修正：改用 `loginLaunch`、`statusHints`，Windows 實機已確認（[12-31](hardware-runs/2026-12-31.md)） |
| 11 | 「螢幕」頁未連線時只有一個按鈕，下方大片空白；Mac 未連線時顯示示範排列 | Windows | 已修正：顯示空狀態卡片，說明連線後才能排列，並提供「到首頁連線」與「設定延伸桌面…」，2026-12-31 實機確認 |
| 12 | 設定頁兩個滑桿的無障礙名稱是目前數值（「1.0×」），不是「游標移動」「捲動」；「慢／標準／快」沒有說明是速度 | Windows | 已修正：明確設定 MSAA 名稱，2026-12-31 以 UI Automation 確認 |
| 13 | 設定頁卡片可收合：「連線與啟動」「共用剪貼簿與檔案」固定展開；「鍵盤與滑鼠」預設展開；「畫面與延伸桌面」「診斷」「安裝與版本」預設收成一列，收合時右側顯示摘要與箭頭；Mac 另有「Mac 權限」，全部授權時收合 | 兩端 | 已同步：Windows 以 `settingsColumnFor` 依展開狀態重算卡片位置，收合卡片內的控制項隱藏、Tab 跳過。Mac 按頁首狀態膠囊會展開並捲到「診斷」；Windows 的膠囊仍開啟獨立的診斷頁。Windows 2026-12-31 實機確認（PR #8）；Windows 的卡片按鈕沒有 UIA ExpandCollapse pattern，見第 18 列 |
| 14 | 配對碼以 3＋3 分段格顯示；朗讀程式只看到一個輸入欄；可以貼上整段數字；配對碼錯誤時清空並把游標放回輸入欄 | 兩端 | 已同步：Mac 在輸入欄上方加分段格；Windows 的輸入欄直接畫成分段格（版面沒有多一列的空間）。Windows 2026-12-31 實機確認：UIA 是一個 Edit，值為輸入的數字（PR #8） |
| 15 | 設定卡片順序不同，Windows 第一、二張卡之間空 46 | Windows | 已修正（`b39562c`）：改成 Mac 的順序，間距都是 12，Windows 實機確認 |
| 16 | 常開卡片的圖示是 `accent` 疊在同色淡底上，幾乎看不見；可收合卡片的圖示沒有方塊 | Mac | 已修正（`b39562c`）：都改用 `SectionIcon`，Mac 實機確認 |
| 17 | 下拉選單撐滿整列，用系統灰色 | Mac | 已修正（`a69b0ab`）：`WorkspaceMenuPicker`。尚未實機驗收 |
| 18 | 可收合卡片的按鈕沒有 UIA ExpandCollapse pattern；改成 MSAA OUTLINEBUTTON 時 UIA 變成沒有 Invoke 的 Pane | Windows | 未修正：維持可 Invoke 的 Button，展開狀態寫在名稱（「，已展開」）與 MSAA 狀態。要補齊需自己實作 UIA provider |
| 19 | 頁首狀態膠囊：Mac 展開並捲到設定頁的「診斷」卡；Windows 開啟獨立的診斷頁 | 兩端 | 保留，尚未決定是否統一 |

## 9. 改介面時的流程

1. 先確認改動屬於第 1 節的哪一個區塊；兩端共用的內容改在 `workspace_ui.py`。
2. 一端改了版面或流程，另一端在同一個 PR 改，或在第 8 節記下差異與原因。
3. 執行第 10 節的工具，產生兩端截圖，逐頁對照第 3 節。
4. 檢查第 5 節的每一種狀態，以及第 4 節的禁止事項。
5. 使用者看得到的變更寫進 `CHANGELOG.md` 的「未發佈」；沒有在實機看過就寫「尚未實機驗收」。
6. 實機截圖與觀察寫進 `docs/hardware-runs/`。

## 10. 截圖與比對工具

**Mac**：在背景把三頁畫成 PNG，不需要操作視窗，也不會動到鍵鼠。

```sh
cd apps/macos
SHARESCREEN_UI_SNAPSHOT_DIR=/path/to/out swift test --filter UISnapshotTests
```

- 產出 10 種狀態共 10 張 `mac-dark-<狀態>.png`：`home`（未配對）、`home-pairing`（輸入配對碼中）、`home-paired`（已配對待連線）、`home-controlling`（鍵鼠控制中）、`home-extending`（延伸桌面使用中）、`home-issue`（錯誤橫幅）、`displays`（未連線卡片）、`displays-arranged`（多螢幕排列）、`settings`（收合後總覽）、`settings-diagnostics`（缺權限並展開診斷）。設定頁依內容高度輸出整頁。
- Windows 截圖用相同的狀態名稱 `windows-<狀態>.png`，對照頁會放在同一列。
- 使用測試用的空設定，所以畫面是「未配對」狀態，有些錯誤訊息（例如 `json malformed`）只出現在測試資料裡。
- 沒有設定環境變數時，這個測試會略過，不影響 `verify.sh`。
- Debug 版也可以用 `SHARESCREEN_UI_TAB=displays|settings` 讓 App 開在指定分頁。

**Windows**：在 Windows 上截 ShareScreen 視窗的每一頁。這個腳本用視窗訊息切換分頁，不送出鍵鼠輸入，也只截 ShareScreen 視窗。

```powershell
powershell -NoProfile -ExecutionPolicy Bypass -File scripts\capture_windows_ui.ps1 -Out $env:TEMP\sharescreen-ui
```

- 產出 `windows-home.png`、`windows-displays.png`、`windows-settings-0.png` 到 `windows-settings-4.png`（捲動 4 次）。
- PrintWindow 可能忽略設定頁捲動時的裁切區域；截圖上的疊字要在實體螢幕上確認，才能當成 bug 回報。
- 從 Mac 透過 hc 執行時，先用 `hc file write` 把腳本放到 Windows，再用 `hc exec` 執行，用 base64 把圖傳回來。

兩端的狀態不同時（例如一端已配對、另一端未配對），只比較版面結構與用詞，不比較顯示的內容。

**對照頁**：把同一個資料夾的 Mac 與 Windows 截圖並排成一頁離線 HTML，可以依頁面篩選、放大，點圖開大圖（Esc 關閉，左右鍵切換）；`--before` 再並排改版前的截圖。截圖和對照頁只放在本機，不提交。

```sh
python3 scripts/render_ui_gallery.py /path/to/out --before /path/to/baseline
```

改視覺前先輸出一份基準，改完再輸出一份，用對照頁逐頁比較。
