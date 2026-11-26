# 測試 fixture

`pointer-traces/` 放實機錄到的游標軌跡（App「連線詳情 → 游標軌跡錄製」產生的 `pointer-trace-*.json`）。

- 檔案只含游標位置、螢幕排列與路由決策，不含按鍵或畫面。
- `PointerTraceTests.testRecordedTracesReplayWithoutBounces` 會重播這個資料夾內的每個檔案，並斷言重播結果沒有「跨越後 200 ms 內回到來源螢幕」。
- 放入重現缺陷的軌跡後，這個測試在修正前應該失敗，修正後應該通過。
