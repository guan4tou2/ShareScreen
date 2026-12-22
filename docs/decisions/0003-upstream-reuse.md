# 0003 上游專案的重用範圍

狀態：有效（2026-10-12 決定）。

## 背景

專案開始時評估了三個上游專案能否直接重用：

- [Display Share](https://github.com/nbkdoesntknowcoding/display-share)：Swift sender、Rust/Tauri receiver、H.264。輸入回傳方向原為 Windows → Mac。
- [Lan Mouse](https://github.com/feschber/lan-mouse)：跨平台輸入共享。
- Deskflow：跨平台輸入共享。

## 決定

- 不複製 Display Share、Lan Mouse 或 Deskflow 的程式碼。三者只作為設計參考。
- Display Share 曾是 streaming adapter 的早期候選。它不能取代整套輸入路由，最後沒有整合。
- 虛擬顯示器使用固定 [VirtualDisplayKit revision](https://github.com/xocialize/VirtualDisplayKit/tree/32227f2ccdbc982f8568dcee33ead2878a9698a6) 的 private declaration header，保留 MIT 授權與 attribution（見 `vendor/VirtualDisplayKit/`）。
- Windows 介面採原生 Win32，不加入 WebView／Tauri 依賴。
- Windows 裝置探索採用 [mdns-sd](https://github.com/keepsimple1/mdns-sd)（Apache-2.0 OR MIT）取代手寫 DNS-SD（2026-12-22）。授權與專案相同，透過 Cargo 相依引入，授權文字由 `scripts/collect_licenses.py` 收入安裝包。

## 規則

日後若整合 GPL 原始碼，必須保留授權與來源，並先完成散布條件檢查。完成前不得宣稱可閉源。
