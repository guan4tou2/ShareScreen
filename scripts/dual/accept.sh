#!/usr/bin/env bash
# Both paired workspaces open. Start and finish with Mac as controller.
set -euo pipefail
cd "$(dirname "$0")/../.."
args=(--windows "${WINDOWS_HOST:?Set WINDOWS_HOST to user@host}")
if [[ -n "${SSH_SOCKET:-}" ]]; then args+=(--socket "$SSH_SOCKET"); fi
case "${1:-}" in
  "") ;;
  --temporary-rule) ;;
  *) echo "Usage: bash scripts/dual/accept.sh [--temporary-rule]" >&2; exit 2 ;;
esac
python3 scripts/workspace_ui.py --check
bash scripts/dual/auto.sh "${args[@]}" "$@"
python3 -B scripts/dual/check_workspace.py
python3 -B scripts/dual/mac_workspace.py --receive
bash scripts/dual/desktop.sh "${args[@]}" --connect
bash scripts/dual/desktop.sh "${args[@]}"
bash scripts/dual/desktop.sh "${args[@]}" --receive
python3 -B scripts/dual/mac_workspace.py --resume
bash scripts/dual/desktop.sh "${args[@]}" --inspect
bash scripts/dual/desktop.sh "${args[@]}" --forward
if [[ "${SHARESCREEN_QA_IME:-0}" == 1 ]]; then
  bash scripts/dual/desktop.sh "${args[@]}" --ime
fi
if [[ "${SHARESCREEN_QA_60:-0}" == 1 ]]; then
  python3 -B scripts/dual/mac_workspace.py --stress60
fi
echo "PASS complete desktop suite"
