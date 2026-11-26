# 0002 定位與相對事件分離（CursorWarpCompensation）

狀態：已撤回（0.6.6，2026-10-30）。

## 背景

0.6.3 實機：Mac 往 Dell 的延伸畫面時，游標跳回 Mac 右側。當時的保存排列是 Windows 在 Mac 左邊、Dell 在兩者上方。

## 假設

程式呼叫 `CGWarpMouseCursorPosition` 之後，下一筆相對事件的 delta 會混入這次定位的位移（warp echo）。扣除這段位移就能消除跳位。

依據是 [SDL Cocoa 滑鼠處理](https://github.com/libsdl-org/SDL/blob/main/src/video/cocoa/SDL_cocoamouse.m) 明確處理 warp 被計入下一筆 delta。這是 NSEvent 的例子，當時沒有在本機用 CGEvent 量測。

## 做法（0.6.4，0.6.5 沿用）

- `CursorWarpCompensation` 在定位前讀取原生實際位置。
- 定位成功後記錄單調時鐘與位置差值，最多暫存 128 筆。
- 處理移動時，只扣除時間戳較早的定位；每筆定位只用一次。
- 先補償，再執行返程舊事件過濾。
- 暫存失效或過量時停止控制。診斷只保留補償次數。

## 結果

- 2026-10-30 使用者在 0.6.5 實機回報：Mac↔Dell 仍會跳回 Mac 或卡住；跨 Windows 或返回有問題。
- 單元測試通過，補償次數有命中。這兩項只證明分支有執行，不證明根因。

## 撤回原因

- 使用者驗收否定了假設。不能用 SDL 的 NSEvent 例子推定 CGEvent 一定帶 warp echo。
- 固定扣除差值在原始 delta 很小時，會產生巨大的反向移動。

0.6.6 刪除 `CursorWarpCompensation` 與只證明該假設的測試。`PointerHandoffBarrier` 改為在每次 Mac 定位後建立時間界線。

## 教訓

- 三次根因假設都靠口頭回報驗證，沒有失敗現場的資料。0.7.1 加入游標軌跡錄製與重播，用錄到的事件判斷根因。
- 計數器命中不是修正有效的證據。
