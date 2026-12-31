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

if command -v cargo-deny >/dev/null 2>&1; then
  echo "== cargo deny (advisories & sources) =="
  cargo deny check advisories sources bans
else
  echo "== cargo deny：略過（可執行 cargo install cargo-deny 啟用本機安全掃描）=="
fi

if [[ "$(uname)" == "Darwin" ]]; then
  echo "== cargo build --release (core, macos) =="
  cargo build --release -p sharescreen-core -p sharescreen-macos -p sharescreen-session

  echo "== swift format lint (apps/macos) =="
  (cd apps/macos && swift format lint --strict --recursive --configuration .swift-format Sources/ShareScreenApp Tests/ShareScreenAppTests Package.swift)

  echo "== swift build (apps/macos) =="
  (cd apps/macos && swift test)

  echo "== C++ native unit tests (ASan + UBSan) =="
  cpp_test_dir="$(mktemp -d "${TMPDIR:-/private/tmp}/ShareScreen-cpp.XXXXXX")"
  for t in aspect_fit covered_window cursor_overlay edge_route; do
    clang++ -std=c++17 -O1 -g -fsanitize=address,undefined -fno-omit-frame-pointer -Wall -Wextra \
      -I crates/sharescreen-windows/native "crates/sharescreen-windows/native/tests/$t.cpp" \
      -o "$cpp_test_dir/$t"
    "$cpp_test_dir/$t"
  done
  rm -rf "$cpp_test_dir"
fi

# The Windows workspace UI test runs only on a Windows host, so a renamed control
# would go unnoticed until then. Compile it here whenever the cross toolchain exists.
mingw="${SHARESCREEN_LLVM_MINGW:-$HOME/Library/Caches/ShareScreen/toolchains/llvm-mingw-20261006-ucrt-macos-universal}"
if [[ -x "$mingw/bin/x86_64-w64-mingw32-clang++" ]]; then
  echo "== Windows workspace UI test compiles =="
  # The same libraries build.rs links for the agent, so a new import fails here first.
  ui_test_dir="$(mktemp -d "${TMPDIR:-/private/tmp}/ShareScreen-ui.XXXXXX")"
  "$mingw/bin/x86_64-w64-mingw32-clang++" -std=c++17 -static -O1 -Wall -Wno-unused-function -Wno-unused-variable \
    crates/sharescreen-windows/native/tests/workspace.cpp -o "$ui_test_dir/workspace.exe" \
    -luser32 -lgdi32 -lgdiplus -loleacc -loleaut32 -lshell32 -lcomdlg32 -ladvapi32 -lole32 -luuid
  rm -rf "$ui_test_dir"
else
  echo "== Windows workspace UI test：略過，找不到 LLVM-MinGW（$mingw）=="
fi

echo "== sim demo =="
cargo run -q -p sharescreen-sim -- demo

# Remember which source passed, so build_all.sh need not test the same commit again.
# Only a clean tree counts: uncommitted or untracked files are not part of the commit.
if [[ -z "$(git status --porcelain 2>/dev/null)" ]] && tree="$(git rev-parse -q --verify 'HEAD^{tree}' 2>/dev/null)"; then
  mkdir -p target && printf '%s\n' "$tree" > target/verified-tree
fi

echo "== 結論：全部PASS =="
