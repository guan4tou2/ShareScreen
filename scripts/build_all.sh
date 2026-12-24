#!/usr/bin/env bash
# Sequential development release: validates and packages, never installs or launches apps.
set -euo pipefail
cd "$(dirname "$0")/.."
[[ "$(uname)" == Darwin ]] || { echo "This combined build requires macOS and the configured Windows cross-toolchain." >&2; exit 1; }
mkdir -p dist
task_lock="dist/.build-all-lock"
if ! mkdir "$task_lock" 2>/dev/null; then
  echo "Another build holds $task_lock. If it was interrupted, confirm it has stopped before removing the lock." >&2
  exit 1
fi
printf '%s\n' "$$" > "$task_lock/pid"
task_stage="準備"
write_status() {
  python3 - "$1" "$task_stage" <<'PY'
import json, os, pathlib, sys
root = pathlib.Path('dist')
temporary = root / 'build-status.json.tmp'
temporary.write_text(json.dumps({'state': sys.argv[1], 'stage': sys.argv[2]}, ensure_ascii=False, indent=2) + '\n')
os.replace(temporary, root / 'build-status.json')
PY
}
finish_build() {
  local task_exit_code="$1"
  if [[ "$task_exit_code" != 0 ]]; then
    write_status failed || true
    echo "建置未完成：${task_stage}。修正後重新執行；舊安裝包不代表本次驗證成功。" >&2
  fi
  rm -f "$task_lock/pid"
  rmdir "$task_lock"
  exit "$task_exit_code"
}
trap 'finish_build "$?"' EXIT
if [[ -f dist/verification.json && -f scripts/archive_release.py ]]; then
  task_stage="備份上版安裝檔"
  python3 scripts/archive_release.py
fi
rm -f dist/verification.json
run_stage() {
  task_stage="$1"; shift
  write_status building
  echo "ShareScreen：$task_stage"
  "$@"
}
preflight() {
  if [[ "${SHARESCREEN_REQUIRE_STABLE_SIGNATURE:-0}" == 1 && -z "${SHARESCREEN_MAC_SIGN_IDENTITY:-}" ]]; then
    echo "正式更新需要固定簽章；請提供 SHARESCREEN_MAC_SIGN_IDENTITY。未提供時不產生假冒正式版的 ad-hoc 成品。" >&2
    return 1
  fi
  # Durable per-user cache: system cleanup removes toolchains kept under /private/tmp.
  local task_toolchain="${SHARESCREEN_LLVM_MINGW:-$HOME/Library/Caches/ShareScreen/toolchains/llvm-mingw-20261006-ucrt-macos-universal}"
  if [[ ! -x "$task_toolchain/bin/x86_64-w64-mingw32-clang" ]]; then
    cat >&2 <<EOF
Windows cross-toolchain is unavailable at: $task_toolchain
Download llvm-mingw-20261006-ucrt-macos-universal.tar.xz from
  https://github.com/mstorsjo/llvm-mingw/releases/tag/20261006
verify SHA-256 a7a19b11048e89372637d26279cdb7c430ed3cf8c1e224310421312bf986ebf6,
extract it to that path, or set SHARESCREEN_LLVM_MINGW to an existing copy.
EOF
    return 1
  fi
  command -v "${SHARESCREEN_HOST_CXX:-c++}" >/dev/null || { echo "Host C++ compiler is unavailable." >&2; return 1; }
  python3 - <<'PY'
import pathlib, re
version = pathlib.Path('VERSION').read_text().strip()
if not re.fullmatch(r'[0-9]+\.[0-9]+\.[0-9]+', version):
    raise SystemExit('Invalid VERSION')
workspace = re.search(r'^\[workspace\.package\]\n(?:.*\n)*?version\s*=\s*"([^"]+)"',
                      pathlib.Path('Cargo.toml').read_text(), re.M)
if not workspace or workspace.group(1) != version:
    raise SystemExit(f'Cargo.toml workspace version must equal VERSION ({version}); update Cargo.toml and Cargo.lock')
PY
}
run_stage "建置環境檢查" preflight
# One build identifier for the Mac app and the Windows installer it carries, so the Mac can
# tell an older Windows build apart and offer its installer (crates/sharescreen-session/src/peer_update.rs).
# Builds of uncommitted changes add their build time.
if [[ -z "${SHARESCREEN_BUILD_ID:-}" ]] && git rev-parse --verify -q HEAD >/dev/null; then
  SHARESCREEN_BUILD_ID="$(git log -1 --format=%ct)-$(git rev-parse --short=12 HEAD)"
  git diff --quiet HEAD -- || SHARESCREEN_BUILD_ID+="-d$(date +%s)"
fi
export SHARESCREEN_BUILD_ID="${SHARESCREEN_BUILD_ID:-}"
echo "建置識別：${SHARESCREEN_BUILD_ID:-（未設定，不提供程式內更新）}"
run_stage "封裝流程測試" python3 scripts/test_build_all.py
# verify.sh records the clean tree it passed; the same tree is not tested twice.
verified_already() {
  [[ -z "$(git status --porcelain 2>/dev/null)" ]] || return 1
  local tree; tree="$(git rev-parse -q --verify 'HEAD^{tree}' 2>/dev/null)" || return 1
  [[ -f target/verified-tree && "$(cat target/verified-tree)" == "$tree" ]]
}
if [[ "${SHARESCREEN_FORCE_VERIFY:-0}" != 1 ]] && verified_already; then
  echo "ShareScreen：程式測試（這個 commit 已通過 verify.sh，略過；SHARESCREEN_FORCE_VERIFY=1 可強制重跑）"
else
  run_stage "程式測試" bash scripts/verify.sh
fi
run_stage "畫面比例檢查" bash scripts/check_receiver_geometry.sh
run_stage "Windows 安裝包" bash scripts/make_windows.sh
run_stage "Mac App" bash scripts/make_app.sh
run_stage "Mac 安裝包" bash scripts/make_mac_dmg.sh
run_stage "成品一致性核對" python3 scripts/check_distribution.py
task_stage="完成"; write_status complete
echo "已完成兩端開發安裝包；版本與雜湊見 dist/verification.json。"
