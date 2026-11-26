#!/usr/bin/env bash
# 冒煙測試：啟動 app，2 秒後確認行程存在再關閉。
set -euo pipefail
cd "$(dirname "$0")/.."
BIN="dist/ShareScreen.app/Contents/MacOS/ShareScreenApp"
"$BIN" & PID=$!
sleep 2
if kill -0 "$PID" 2>/dev/null; then
  echo "SMOKE OK: app is running (pid $PID)"
  kill "$PID"
  exit 0
else
  echo "SMOKE FAIL: app exited immediately" >&2
  exit 1
fi
