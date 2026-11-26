# FFI 邊界的 panic 處理

日期：2026-11-26。狀態：採用。

## 背景

Rust 對 Swift 匯出 35 個（另有 5 個是 Windows 管理視窗與安裝程式的 C++ 回呼，本次未逐一盤點） `extern "C"` 函式：`sharescreen-core/src/ffi.rs` 10 個、`sharescreen-session/src/ffi.rs` 19 個、`sharescreen-session/src/pairing_ffi.rs` 3 個、`sharescreen-macos/src/ffi.rs` 3 個。這些函式沒有 `catch_unwind`。`catch_unwind` 只出現在 session 的背景 task 與 Windows 的安裝／管理視窗執行緒。

## 盤點結果

FFI 檔案內可能 panic 的位置共 8 處：

| 位置 | 來源 | 觸發條件 |
|---|---|---|
| `session/ffi.rs:179`、`193`、`357`、`371`、`417` | `Mutex::lock().unwrap()` | 另一個執行緒在持鎖時已經 panic |
| `session/pairing_ffi.rs:33` | `serde_json::to_string(...).unwrap()` | 序列化自有型別失敗；目前型別不會失敗 |
| `session/pairing_ffi.rs:35` | `CString::new(...).unwrap()` | 字串含 NUL；JSON 會跳脫 NUL |
| `macos/ffi.rs:53` | `Ident::new(id).expect(...)` | 靜態識別字不合法；屬於程式錯誤 |

沒有任何一處能由 Swift 傳入的資料直接觸發。

## 決策

不在每個 FFI 入口加 `catch_unwind`，也不設定 `panic = "abort"`。

理由：

1. Rust 1.81 起，panic 從 `extern "C"` 函式往外展開時，執行期直接中止程序。這是定義明確的行為，不是未定義行為。本專案使用 Rust 1.94.1。
2. 程序中止是安全方向。Mac App 結束時系統移除事件 tap，鍵鼠回到本機。Windows 端 worker 結束時，獨立 guardian 釋放按住的按鍵。
3. 在入口攔截 panic 並回傳錯誤，會讓程式帶著中毒的鎖繼續執行。這比中止更難推理。
4. `panic = "abort"` 會連帶移除測試與背景 task 現有的 `catch_unwind` 隔離。

## 後續規則

- 新增 FFI 函式時，處理外部輸入的路徑回傳錯誤值，不使用 `unwrap`／`expect`。
- `unwrap`／`expect` 只用於程式不變量，並在旁邊寫明不變量。
- Guardian 在 worker 異常結束時釋放按鍵的實機驗收屬於規格書 R4 第 2 項，尚未執行。
