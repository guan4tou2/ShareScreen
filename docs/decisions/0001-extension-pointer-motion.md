# 0001 Mac 延伸獨立游標速度（ExtensionPointerMotion）

狀態：已撤回（0.6.6，2026-10-30）。需求仍開放。

## 背景

2026-10-21 使用者回報：在 Dell 的 Mac 延伸畫面上，游標移動距離偏短，要滑很遠。使用者把問題分類為「移動距離變短」，不是串流延遲。

## 假設

虛擬螢幕的游標速度可以由程式獨立放大，不影響 Mac 實體螢幕的手感。

## 做法（0.6.3）

- 新增設定欄位 `extension_pointer_gain`，範圍 0.5–3，缺值 1.5，相容舊 v1 設定。
- `ExtensionPointerMotion` 只在活動的虛擬 Mac surface 上累積相對位移，依 native／logical 比例保留小數。
- 累積後的位移走原有 Rust 路由，程式再把原生游標定位到計算出的位置。
- 交接、停止、Space 切換、倍率變更時清除小數餘數。

## 結果

- 0.6.3 實機：Mac 往 Dell 時游標跳回 Mac 右側，拖曳與往返未通過。
- 0.6.4、0.6.5 嘗試用定位補償修正（見 [0002](0002-cursor-warp-compensation.md)），實機仍失敗。

## 撤回原因

持續定位（warp）會重寫 macOS 的原生游標追蹤。程式每一筆移動都重新定位，定位的副作用和原生事件互相干擾。0.6.6 刪除 `ExtensionPointerMotion`，Mac 所有 surface 回到原生位置映射。

## 保留事項

- `extension_pointer_gain` 仍保存在 `StoredConfigV1`，App 與介面不使用它。
- 「Dell 上游標速度」的需求尚未完成。[SPEC_0.7_IMPROVEMENT.md](../SPEC_0.7_IMPROVEMENT.md) 的 R3 與待決事項 D3 會重新評估。
