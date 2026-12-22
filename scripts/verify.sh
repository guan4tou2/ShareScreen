#!/usr/bin/env bash
# ShareScreen 本機驗證脚本：fmt + clippy + test + swift build（macOS）。
# Windows-only 邏輯測試於 CI windows-latest 跑；本脚本僅覆盖 macOS 主機。
set -euo pipefail
cd "$(dirname "$0")/.."

if [[ "$(uname)" == "Darwin" ]]; then export MACOSX_DEPLOYMENT_TARGET=13.0; fi

python3 scripts/workspace_ui.py --check
echo "== cargo fmt =="
cargo fmt --all --check

echo "== cargo clippy =="
cargo clippy --workspace --all-targets -- -D warnings

echo "== cargo test =="
cargo test --workspace

if [[ "$(uname)" == "Darwin" ]]; then
  echo "== cargo build --release (core, macos) =="
  cargo build --release -p sharescreen-core -p sharescreen-macos -p sharescreen-session

  echo "== swift format lint (apps/macos) =="
  (cd apps/macos && swift format lint --strict --recursive --configuration .swift-format Sources/ShareScreenApp Tests/ShareScreenAppTests Package.swift)

  echo "== swift build (apps/macos) =="
  (cd apps/macos && swift test)
fi

echo "== sim demo =="
cargo run -q -p sharescreen-sim -- demo

echo "== 結論：全部PASS =="
